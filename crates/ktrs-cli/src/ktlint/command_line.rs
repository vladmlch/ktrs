//! Port of ktlint-cli `internal/KtlintCommandLine.kt` (and `Main.kt`, `ExitCode.kt`): the `ktlint` command.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use ktrs_lint::editorconfig::{KtlintVersion, RuleExecution, create_rule_execution_editor_config_property};
use ktrs_lint::rule_provider::{RuleV2Provider, property_types};
use ktrs_lint::{EditorConfigDefaults, EditorConfigOverride, KtLintRuleEngine};

use crate::ktlint::args::{KtlintArgs, Parsed, Subcommand, USAGE_MAIN, parse_args};
use crate::ktlint::baseline::{Baseline, BaselineStatus, load_baseline};
use crate::ktlint::console::Console;
use crate::ktlint::file_utils::expand_tilde_to_full_path;
use crate::ktlint::gradle;
use crate::ktlint::patterns::replace_with_patterns_from_stdin_or_default_patterns_when_empty;
use crate::ktlint::jar_providers::jvm_only_jar;
use crate::ktlint::jpath::JPath;
use crate::ktlint::ktlint_jar::{JvmEnv, run_ktlint_jar};
use crate::ktlint::logger::{EDITOR_CONFIG_DEFAULTS_LOADER, KTLINT_COMMAND_LINE, Logger};
use crate::ktlint::process::Processor;
use crate::ktlint::reporter::ReporterEnvironment;
use crate::ktlint::reporter_aggregator::{Context, ReporterSettings, aggregated_reporter};
use crate::ktlint::run::Run;
use crate::ktlint::subcommands;
use crate::ktlint::version::{exit_value, release, with_ktlint_version};

/// `ExitCode`: values external integrations depend on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitCode {
    Ok = 0,
    HasUnfixedLintErrorsAfterFormat = 1,
    IoException = 2,
    ParseExceptionStdin = 3,
    ExceptionStdin = 4,
    FileNotFound = 5,
    InvalidRulesetJar = 6,
    InvalidReporterConfiguration = 7,
    InvalidBaseline = 8,
    ParseExceptionAfterFormat = 123,
}

/// How a run ends early: `exitKtLintProcess(code)`, a Clikt usage error, or an uncaught JVM exception.
#[derive(Debug)]
pub enum Exit {
    Code(ExitCode),
    Usage(String),
    Crash(String),
}

/// The `ktlint` command, run in `working_dir` (the JVM's `user.dir`).
pub struct KtlintCli {
    pub console: Console,
    pub working_dir: JPath,
    pub user_home: String,
    /// Where a run that loads a JVM-only JAR finds `java` and the ktlint jar.
    pub jvm: JvmEnv,
}

impl KtlintCli {
    pub fn from_env() -> KtlintCli {
        let working_dir = std::env::current_dir().map(|d| JPath::from_path(&d)).unwrap_or_else(|_| JPath::parse(".").unwrap());
        let user_home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
        KtlintCli { console: Console::std(), working_dir, user_home, jvm: JvmEnv::from_env() }
    }

    pub fn run(&self, argv: &[String]) -> i32 {
        let (args, subcommand) = match parse_args(argv, &self.working_dir.to_path_buf()) {
            Parsed::Message(text) => {
                self.console.out(&text);
                return 0;
            }
            Parsed::UsageError { usage, message } => return self.usage_error(&usage, &message),
            Parsed::Error(message) => {
                self.console.println_err(&message);
                return 1;
            }
            Parsed::Run(args, subcommand) => (args, subcommand),
        };
        let loads_jars = matches!(subcommand, None | Some(Subcommand::GenerateEditorConfig(_)));
        if let Some(jar) = jvm_only_jar(&args, &self.working_dir, &self.user_home).filter(|_| loads_jars) {
            return run_ktlint_jar(&self.jvm, args.ktlint_version, argv, &self.working_dir.to_path_buf(), &self.console, &jar);
        }
        let logger = Logger::new(self.console.clone(), args.min_log_level, args.ktlint_version);
        let result = match subcommand {
            None => self.lint_or_format(&args, &logger),
            Some(Subcommand::GenerateEditorConfig(code_style)) => self
                .rule_providers(&args, &logger)
                .and_then(|providers| subcommands::generate_editor_config(self, providers, code_style, &logger, args.ktlint_version)),
            Some(Subcommand::InstallGitPreCommitHook) => subcommands::install_git_hook(self, subcommands::pre_commit(args.ktlint_version)),
            Some(Subcommand::InstallGitPrePushHook) => subcommands::install_git_hook(self, subcommands::pre_push(args.ktlint_version)),
        };
        self.exit_code(result, &logger, args.ktlint_version)
    }

    /// Lints (or formats) with already parsed options: `ktrs lint`.
    pub fn run_lint(&self, args: &KtlintArgs) -> i32 {
        let logger = Logger::new(self.console.clone(), args.min_log_level, args.ktlint_version);
        let result = self.lint_or_format(args, &logger);
        self.exit_code(result, &logger, args.ktlint_version)
    }

    fn exit_code(&self, result: Result<(), Exit>, logger: &Logger, ktlint_version: KtlintVersion) -> i32 {
        match result {
            Ok(()) => 0,
            Err(Exit::Code(code)) => {
                let value = exit_value(ktlint_version, code);
                logger.debug(KTLINT_COMMAND_LINE, || format!("Exit ktlint with exit code: {value}"));
                value
            }
            Err(Exit::Usage(message)) => self.usage_error(USAGE_MAIN, &message),
            Err(Exit::Crash(exception)) => {
                self.console.println_err(&format!("Exception in thread \"main\" {exception}"));
                // A file worker's exception, wrapped by `Future.get`: the JVM prints the cause too.
                if let Some(cause) = exception.strip_prefix("java.util.concurrent.ExecutionException: ") {
                    self.console.println_err(&format!("Caused by: {cause}"));
                }
                1
            }
        }
    }

    fn usage_error(&self, usage: &str, message: &str) -> i32 {
        self.console.err(&format!("{usage}\n\nError: {message}\n"));
        1
    }

    /// 1.x resolves the patterns first, the `.editorconfig` override before the defaults, and loads the baseline
    /// once the engine is set up; 2.0 starts with the baseline and resolves the patterns last.
    fn lint_or_format(&self, args: &KtlintArgs, logger: &Logger) -> Result<(), Exit> {
        if args.stdin && args.patterns_from_stdin.is_some() {
            return Err(Exit::Usage("option --stdin cannot be used with --patterns-from-stdin".to_owned()));
        }
        let is_1_x = args.ktlint_version.is_1_x();
        let patterns = || replace_with_patterns_from_stdin_or_default_patterns_when_empty(args, &self.console, logger);
        let patterns_1_x = is_1_x.then(patterns);
        let baseline_2_0 = if is_1_x { None } else { Some(self.build_baseline(args, logger)?) };
        let rule_providers = self.rule_providers(args, logger)?;
        let (editor_config_defaults, editor_config_override) = if is_1_x {
            let editor_config_override = self.build_editor_config_override(args, &rule_providers, logger)?;
            (self.editor_config_defaults(args, &rule_providers, logger)?, editor_config_override)
        } else {
            let editor_config_defaults = self.editor_config_defaults(args, &rule_providers, logger)?;
            (editor_config_defaults, self.build_editor_config_override(args, &rule_providers, logger)?)
        };
        let engine_logger = logger.clone();
        let engine = KtLintRuleEngine::with_editor_config(rule_providers, editor_config_defaults, editor_config_override)
            .with_engine_warnings(Arc::new(move |name, message| engine_logger.warn(name, || message.to_owned())));
        let engine = if args.stdin && args.ktlint_version.is_1_5() && args.stdin_path.is_some() {
            engine.with_relative_stdin_base(self.working_dir.to_path_buf())
        } else {
            engine
        };
        let baseline = match baseline_2_0 {
            Some(baseline) => baseline,
            None => self.build_baseline(args, logger)?,
        };
        let env = ReporterEnvironment {
            user_home: Some(if args.ktrs_lint.sarif_relative_to_working_dir {
                self.working_dir.to_path_buf()
            } else {
                self.user_home.clone().into()
            }),
            working_dir: self.working_dir.to_path_buf(),
            ktlint_release: release(args.ktlint_version),
        };
        let settings = ReporterSettings {
            reporter_configurations: &args.reporter_configurations,
            color: args.color,
            color_name: &args.color_name,
            stdin: args.stdin,
            format: args.format,
            relative: args.relative,
            gradle_events: args.gradle_events.as_deref(),
            github: args.ktrs_lint.github_reporter,
            library: args.kotlinter_events.is_some(),
        };
        let cx = Context { console: &self.console, logger, working_dir: &self.working_dir, user_home: &self.user_home, env: &env };
        let run = Run {
            processor: Processor {
                engine: &engine,
                console: &self.console,
                logger,
                format: args.format,
                ignore_autocorrect_failures: args.ignore_autocorrect_failures,
                force_lint_after_format: args.force_lint_after_format,
                rerun_format_after_autocorrect: !args.no_rerun_format_after_autocorrect,
                ktlint_version: args.ktlint_version,
                contains_unfixed_lint_errors: AtomicBool::new(false),
                gradle: args.gradle_events.is_some(),
            },
            args,
            file_number: AtomicUsize::new(0),
            error_number: AtomicUsize::new(0),
            advise_to_use_format: AtomicBool::new(false),
        };
        if let Some(events) = args.kotlinter_events.as_deref().filter(|_| !args.stdin) {
            return self.kotlinter(&run, &patterns_1_x.unwrap_or_else(patterns), &settings, &cx, events);
        }
        let reporter = aggregated_reporter(&baseline, &settings, &cx)?;
        run.run(self, &patterns_1_x.unwrap_or_else(patterns), &baseline, reporter)
    }

    fn build_editor_config_override(&self, args: &KtlintArgs, rule_providers: &[RuleV2Provider], logger: &Logger) -> Result<EditorConfigOverride, Exit> {
        let mut overrides = Vec::new();
        if args.stdin && args.stdin_path.as_deref().is_none_or(|p| p.trim().is_empty()) {
            logger.debug(KTLINT_COMMAND_LINE, || {
                "Add editor config override to disable 'filename' rule which can not be used in combination with reading from <stdin>"
                    .to_owned()
            });
            let filename = create_rule_execution_editor_config_property("standard:filename", RuleExecution::Disabled);
            overrides.push((filename.into(), Some("disabled".to_owned())));
        }
        overrides.extend(gradle::editor_config_override(&args.editor_config_overrides, rule_providers).map_err(Exit::Crash)?);
        let editor_config_override =
            if overrides.is_empty() { EditorConfigOverride::empty() } else { EditorConfigOverride::from(overrides) };
        Ok(with_ktlint_version(editor_config_override, args.ktlint_version))
    }

    /// 2.0 ends the run on a baseline it cannot parse (the loader has logged why and deleted it); 1.x rewrites it.
    fn build_baseline(&self, args: &KtlintArgs, logger: &Logger) -> Result<Baseline, Exit> {
        if args.stdin || args.baseline_path.trim().is_empty() {
            return Ok(Baseline::disabled());
        }
        let baseline = load_baseline(&args.baseline_path, &self.working_dir.to_path_buf(), logger, &self.console, args.ktlint_version);
        if baseline.status == BaselineStatus::Invalid && !args.ktlint_version.is_1_x() {
            return Err(Exit::Code(ExitCode::InvalidBaseline));
        }
        Ok(baseline)
    }

    fn editor_config_defaults(&self, args: &KtlintArgs, rule_providers: &[RuleV2Provider], logger: &Logger) -> Result<EditorConfigDefaults, Exit> {
        let Some(path) = args.editor_config_path.as_ref().map(|p| expand_tilde_to_full_path(p, &self.user_home)) else {
            return Ok(EditorConfigDefaults::empty());
        };
        if path.trim().is_empty() {
            return Ok(EditorConfigDefaults::empty());
        }
        let resolved = self.working_dir.resolve(&path).map(|p| p.to_path_buf()).unwrap_or_else(|| path.clone().into());
        let file = if resolved.is_dir() { resolved.join(".editorconfig") } else { resolved.clone() };
        if !file.exists() {
            logger.warn(EDITOR_CONFIG_DEFAULTS_LOADER, || format!("File or directory '{path}' is not found. Can not load '.editorconfig' properties"));
            return Ok(EditorConfigDefaults::empty());
        }
        EditorConfigDefaults::load(Some(&resolved), &property_types(rule_providers))
            .map_err(|e| Exit::Crash(format!("org.ec4j.core.parser.ParseException: {e}")))
    }
}
