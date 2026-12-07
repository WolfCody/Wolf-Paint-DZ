package com.dzekiwolf.wolfpaintdz.ui.editor

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.BorderStroke
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.dzekiwolf.wolfpaintdz.R

/**
 * These presets intentionally configure only properties implemented by BrushState
 * and the current Rust brush engine. They are parameter profiles, not texture tips.
 */
internal enum class BuiltInBrushPreset(
    val hardness: Float,
    val flow: Float,
    val opacity: Float,
    val titleRes: Int,
    val descriptionRes: Int,
) {
    SOFT_EDGE(
        hardness = 0.24f,
        flow = 0.48f,
        opacity = 0.86f,
        titleRes = R.string.brush_preset_soft_title,
        descriptionRes = R.string.brush_preset_soft_description,
    ),
    BALANCED(
        hardness = 0.76f,
        flow = 0.88f,
        opacity = 1f,
        titleRes = R.string.brush_preset_balanced_title,
        descriptionRes = R.string.brush_preset_balanced_description,
    ),
    CRISP_EDGE(
        hardness = 1f,
        flow = 1f,
        opacity = 1f,
        titleRes = R.string.brush_preset_crisp_title,
        descriptionRes = R.string.brush_preset_crisp_description,
    ),
    SKETCH_FLOW(
        hardness = 0.84f,
        flow = 0.38f,
        opacity = 0.88f,
        titleRes = R.string.brush_preset_sketch_title,
        descriptionRes = R.string.brush_preset_sketch_description,
    ),
    WASH(
        hardness = 0.34f,
        flow = 0.52f,
        opacity = 0.48f,
        titleRes = R.string.brush_preset_wash_title,
        descriptionRes = R.string.brush_preset_wash_description,
    );

    fun applyTo(brush: BrushState): BrushState = brush.copy(
        hardness = hardness,
        flow = flow,
        opacity = opacity,
        eraser = false,
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun BrushPresetLibrarySheet(
    brush: BrushState,
    onBrushChanged: (BrushState) -> Unit,
    onDismiss: () -> Unit,
) {
    val brushColor = Color(brush.r / 255f, brush.g / 255f, brush.b / 255f)

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = LocalEditorWindowColors.current.container,
        contentColor = LocalEditorWindowColors.current.foreground,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(max = 680.dp)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
                .padding(bottom = 28.dp)
                .testTag("editor_brush_preset_library"),
            verticalArrangement = Arrangement.spacedBy(9.dp),
        ) {
            Text(
                text = stringResource(R.string.brush_library_title),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )
            Text(
                text = stringResource(R.string.brush_library_note),
                color = LocalEditorWindowColors.current.secondary,
                style = MaterialTheme.typography.bodySmall,
            )
            HorizontalDivider(color = LocalEditorWindowColors.current.border.copy(alpha = 0.8f))

            BuiltInBrushPreset.entries.forEach { preset ->
                val selected = brush.hardness == preset.hardness &&
                    brush.flow == preset.flow &&
                    brush.opacity == preset.opacity &&
                    !brush.eraser
                Surface(
                    onClick = {
                        onBrushChanged(preset.applyTo(brush))
                        onDismiss()
                    },
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("brush_preset_${preset.name.lowercase()}"),
                    color = if (selected) {
                        LocalEditorWindowColors.current.accentSurface
                    } else {
                        LocalEditorWindowColors.current.actionSurface.copy(alpha = 0.78f)
                    },
                    shape = RoundedCornerShape(13.dp),
                    border = BorderStroke(
                        width = 1.dp,
                        color = if (selected) {
                            LocalEditorWindowColors.current.accent.copy(alpha = 0.7f)
                        } else {
                            LocalEditorWindowColors.current.border.copy(alpha = 0.65f)
                        },
                    ),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        BrushPresetPreview(
                            preset = preset,
                            color = brushColor,
                        )
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .padding(start = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Text(
                                text = stringResource(preset.titleRes),
                                color = LocalEditorWindowColors.current.foreground,
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = stringResource(preset.descriptionRes),
                                color = LocalEditorWindowColors.current.secondary,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                        if (selected) {
                            Text(
                                text = "✓",
                                color = LocalEditorWindowColors.current.accentText,
                                style = MaterialTheme.typography.titleMedium,
                                modifier = Modifier.padding(start = 8.dp),
                            )
                        }
                    }
                }
            }

            Text(
                text = stringResource(R.string.brush_library_supported_note),
                color = LocalEditorWindowColors.current.secondary,
                style = MaterialTheme.typography.labelSmall,
            )
        }
    }
}

@Composable
private fun BrushPresetPreview(
    preset: BuiltInBrushPreset,
    color: Color,
) {
    Canvas(Modifier.size(width = 76.dp, height = 40.dp)) {
        val start = Offset(7.dp.toPx(), size.height * 0.62f)
        val end = Offset(size.width - 7.dp.toPx(), size.height * 0.38f)
        val flowAlpha = (preset.flow * preset.opacity).coerceIn(0f, 1f)
        val haloAlpha = ((1f - preset.hardness) * flowAlpha * 0.24f).coerceIn(0f, 0.24f)

        if (haloAlpha > 0f) {
            drawLine(
                color = color.copy(alpha = haloAlpha),
                start = start,
                end = end,
                strokeWidth = 10.dp.toPx(),
                cap = StrokeCap.Round,
            )
        }
        drawLine(
            color = color.copy(alpha = flowAlpha),
            start = start,
            end = end,
            strokeWidth = (3.5f + preset.hardness * 4.5f).dp.toPx(),
            cap = StrokeCap.Round,
        )
    }
}
