package com.levochkaa.openarc

import android.graphics.Color
import android.os.Bundle
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import uniffi.openarc_core.coreSiteSearchDefaults

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContentView(
            TextView(this).apply {
                setTextColor(Color.WHITE)
                setPadding(48, 240, 48, 48)
                Thread {
                    val start = System.nanoTime()
                    val count = coreSiteSearchDefaults().size
                    val first = (System.nanoTime() - start) / 1_000_000
                    post { text = "Site searches from the core: $count, $first ms" }
                }.start()
            },
        )
    }
}
