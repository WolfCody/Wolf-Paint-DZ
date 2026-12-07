package com.dzekiwolf.wolfpaintdz.ui.editor

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class BrushPresetLibraryTest {

    @Test
    fun applyingAnyPresetPreservesSizeAndColourButUpdatesSupportedProfileValues() {
        val original = BrushState(
            size = 37f,
            hardness = 0.67f,
            opacity = 0.6f,
            flow = 0.42f,
            r = 12,
            g = 34,
            b = 56,
            eraser = true,
        )

        BuiltInBrushPreset.entries.forEach { preset ->
            val updated = preset.applyTo(original)

            assertEquals(original.size, updated.size, 0f)
            assertEquals(original.r, updated.r)
            assertEquals(original.g, updated.g)
            assertEquals(original.b, updated.b)
            assertEquals(preset.hardness, updated.hardness, 0f)
            assertEquals(preset.flow, updated.flow, 0f)
            assertEquals(preset.opacity, updated.opacity, 0f)
            assertFalse(updated.eraser)
        }
    }

    @Test
    fun allBuiltInPresetParametersStayInsideEngineRanges() {
        BuiltInBrushPreset.entries.forEach { preset ->
            assertEquals(true, preset.hardness in 0f..1f)
            assertEquals(true, preset.flow in 0f..1f)
            assertEquals(true, preset.opacity in 0f..1f)
        }
    }
}
