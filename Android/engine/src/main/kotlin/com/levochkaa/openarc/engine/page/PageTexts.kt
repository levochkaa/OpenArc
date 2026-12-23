package com.levochkaa.openarc.engine.page

/** The words an engine shows in a page or puts in a question, in the app's language, which may change while it runs. */
class PageTexts(
    /** The reader's button that brings the page back. */
    val normalPage: () -> String,
    /** Asked before a page's address goes to an app that is not known. */
    val openInAnotherApp: () -> String,
    val openInApp: (appName: String) -> String,
)
