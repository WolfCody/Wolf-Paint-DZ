package com.dzekiwolf.wolfpaintdz.ui.editor

import android.content.Context
import android.content.SharedPreferences

internal enum class EditorWindowColor { BLACK, WHITE }

internal enum class SmallCanvasScalingMode {
    PIXELATE_SMALL_CANVAS,
    FOLLOW_INTERPOLATION,
}

internal enum class ToolPickerPosition { POPUP, BOTTOM_SHEET }

private const val DEFAULT_CHROME_OPACITY = 0.82f
private const val MIN_CHROME_OPACITY = 0.55f

internal data class EditorSettings(
    val windowColor: EditorWindowColor = EditorWindowColor.BLACK,
    val chromeOpacity: Float = DEFAULT_CHROME_OPACITY,
    val interpolateWhenZooming: Boolean = false,
    val smallCanvasScalingMode: SmallCanvasScalingMode = SmallCanvasScalingMode.PIXELATE_SMALL_CANVAS,
    val suggestProcessingAfterImport: Boolean = true,
    val toolPickerPosition: ToolPickerPosition = ToolPickerPosition.POPUP,
)

internal class EditorSettingsStore(context: Context) {
    private val preferences: SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)

    fun load(): EditorSettings = EditorSettings(
        windowColor = readEnum(KEY_WINDOW_COLOR, EditorWindowColor.BLACK),
        chromeOpacity = preferences.getFloat(KEY_CHROME_OPACITY, DEFAULT_CHROME_OPACITY)
            .takeIf { it.isFinite() }
            ?.coerceIn(MIN_CHROME_OPACITY, 1f)
            ?: DEFAULT_CHROME_OPACITY,
        interpolateWhenZooming = preferences.getBoolean(KEY_INTERPOLATION, false),
        smallCanvasScalingMode = readEnum(
            KEY_SMALL_CANVAS_SCALING,
            SmallCanvasScalingMode.PIXELATE_SMALL_CANVAS,
        ),
        suggestProcessingAfterImport = preferences.getBoolean(KEY_SUGGEST_IMPORT_PROCESSING, true),
        toolPickerPosition = readEnum(KEY_TOOL_PICKER_POSITION, ToolPickerPosition.POPUP),
    )

    fun save(settings: EditorSettings) {
        preferences.edit()
            .putString(KEY_WINDOW_COLOR, settings.windowColor.name)
            .putFloat(KEY_CHROME_OPACITY, settings.chromeOpacity.coerceIn(MIN_CHROME_OPACITY, 1f))
            .putBoolean(KEY_INTERPOLATION, settings.interpolateWhenZooming)
            .putString(KEY_SMALL_CANVAS_SCALING, settings.smallCanvasScalingMode.name)
            .putBoolean(KEY_SUGGEST_IMPORT_PROCESSING, settings.suggestProcessingAfterImport)
            .putString(KEY_TOOL_PICKER_POSITION, settings.toolPickerPosition.name)
            .apply()
    }

    private inline fun <reified T : Enum<T>> readEnum(key: String, default: T): T {
        val stored = preferences.getString(key, null) ?: return default
        return enumValues<T>().firstOrNull { it.name == stored } ?: default
    }

    private companion object {
        const val PREFERENCES_NAME = "wolf_paint_editor_preferences"
        const val KEY_WINDOW_COLOR = "window_color"
        const val KEY_CHROME_OPACITY = "chrome_opacity"
        const val KEY_INTERPOLATION = "interpolate_when_zooming"
        const val KEY_SMALL_CANVAS_SCALING = "small_canvas_scaling"
        const val KEY_SUGGEST_IMPORT_PROCESSING = "suggest_import_processing"
        const val KEY_TOOL_PICKER_POSITION = "tool_picker_position"
    }
}
