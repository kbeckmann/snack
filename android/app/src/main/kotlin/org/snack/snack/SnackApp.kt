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
        if (level == ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) return images.shrink()
        images.clear()
        model.send("low_memory")
    }
}
