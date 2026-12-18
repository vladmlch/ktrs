val foo122: () -> String =
    run {
        bar();
        // Removing the semicolon on the line above results in a compile error!
        @Baz
        { "foo" }
    }