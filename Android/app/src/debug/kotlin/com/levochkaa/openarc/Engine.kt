package com.levochkaa.openarc

import android.content.Context
import com.levochkaa.openarc.engine.BrowserEngine
import com.levochkaa.openarc.engine.page.PageTexts
import com.levochkaa.openarc.engine.webview.WebViewEngine

/** The build with Chromium brings its own file with this function; nothing else in the app names an engine. */
internal fun createEngine(context: Context, texts: PageTexts): BrowserEngine = WebViewEngine(context, texts)
