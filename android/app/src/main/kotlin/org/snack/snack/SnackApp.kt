package org.snack.snack

import android.app.Application
import android.content.ComponentCallbacks2
import org.snack.snack.images.ImageStore
import org.snack.snack.phone.Lifecycle

class SnackApp : Application() {
    val model by lazy { AppModel(this) }
    val life by lazy { Lifecycle(this, model).apply { start() } }
    val images by lazy { ImageStore() }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        // What is on screen keeps its images; the rest is read again if needed.
        images.clear()
        if (level != ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) model.send("low_memory")
    }
}
