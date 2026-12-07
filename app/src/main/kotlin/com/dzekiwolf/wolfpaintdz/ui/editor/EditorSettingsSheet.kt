package com.dzekiwolf.wolfpaintdz.ui.editor

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.dzekiwolf.wolfpaintdz.R

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun EditorSettingsSheet(
    settings: EditorSettings,
    onSettingsChanged: (EditorSettings) -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = LocalEditorWindowColors.current
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = colors.container, contentColor = colors.foreground) {
        Column(
            Modifier.fillMaxWidth().heightIn(max = 680.dp).verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp).padding(bottom = 28.dp).testTag("editor_settings_sheet"),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(stringResource(R.string.editor_settings_title), color = colors.foreground,
                style = MaterialTheme.typography.titleLarge)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.settings_window_color), color = colors.foreground,
                    style = MaterialTheme.typography.titleSmall)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(
                        selected = settings.windowColor == EditorWindowColor.BLACK,
                        onClick = { onSettingsChanged(settings.copy(windowColor = EditorWindowColor.BLACK)) },
                        label = { Text(stringResource(R.string.settings_black)) },
                        modifier = Modifier.testTag("settings_window_black"),
                    )
                    FilterChip(
                        selected = settings.windowColor == EditorWindowColor.WHITE,
                        onClick = { onSettingsChanged(settings.copy(windowColor = EditorWindowColor.WHITE)) },
                        label = { Text(stringResource(R.string.settings_white)) },
                        modifier = Modifier.testTag("settings_window_white"),
                    )
                }
            }
            HorizontalDivider(color = colors.border)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        stringResource(R.string.settings_canvas_ui_opacity),
                        modifier = Modifier.weight(1f),
                        color = colors.foreground,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Text(
                        "${(settings.chromeOpacity * 100).toInt()}%",
                        color = colors.secondary,
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
                Slider(
                    value = settings.chromeOpacity.coerceIn(0.55f, 1f),
                    onValueChange = { onSettingsChanged(settings.copy(chromeOpacity = it)) },
                    valueRange = 0.55f..1f,
                    modifier = Modifier.fillMaxWidth().testTag("settings_chrome_opacity"),
                )
                Text(
                    stringResource(R.string.settings_canvas_ui_opacity_note),
                    color = colors.secondary,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            HorizontalDivider(color = colors.border)
            SettingsSwitchRow(
                stringResource(R.string.settings_interpolation), settings.interpolateWhenZooming,
                "settings_interpolation",
            ) { onSettingsChanged(settings.copy(interpolateWhenZooming = it)) }
            SettingsDropdownRow(
                title = stringResource(R.string.settings_scaling_default),
                selected = when (settings.smallCanvasScalingMode) {
                    SmallCanvasScalingMode.PIXELATE_SMALL_CANVAS -> stringResource(R.string.settings_pixelate_small_canvas)
                    SmallCanvasScalingMode.FOLLOW_INTERPOLATION -> stringResource(R.string.settings_follow_interpolation)
                },
                testTag = "settings_small_canvas_scaling",
                options = listOf(
                    DropdownOption(SmallCanvasScalingMode.PIXELATE_SMALL_CANVAS.name, stringResource(R.string.settings_pixelate_small_canvas)),
                    DropdownOption(SmallCanvasScalingMode.FOLLOW_INTERPOLATION.name, stringResource(R.string.settings_follow_interpolation)),
                ),
            ) { key ->
                val mode = SmallCanvasScalingMode.entries.firstOrNull { it.name == key }
                    ?: SmallCanvasScalingMode.PIXELATE_SMALL_CANVAS
                onSettingsChanged(settings.copy(smallCanvasScalingMode = mode))
            }
            HorizontalDivider(color = colors.border)
            SettingsSwitchRow(
                stringResource(R.string.settings_suggest_processing_after_import),
                settings.suggestProcessingAfterImport, "settings_suggest_processing_after_import",
            ) { onSettingsChanged(settings.copy(suggestProcessingAfterImport = it)) }
            Text(stringResource(R.string.settings_import_processing_note), color = colors.secondary,
                style = MaterialTheme.typography.bodySmall)
            SettingsDropdownRow(
                title = stringResource(R.string.settings_tool_picker_position),
                selected = when (settings.toolPickerPosition) {
                    ToolPickerPosition.POPUP -> stringResource(R.string.settings_popup)
                    ToolPickerPosition.BOTTOM_SHEET -> stringResource(R.string.settings_bottom_sheet)
                },
                testTag = "settings_tool_picker_position",
                options = listOf(
                    DropdownOption(ToolPickerPosition.POPUP.name, stringResource(R.string.settings_popup)),
                    DropdownOption(ToolPickerPosition.BOTTOM_SHEET.name, stringResource(R.string.settings_bottom_sheet)),
                ),
            ) { key ->
                val position = ToolPickerPosition.entries.firstOrNull { it.name == key } ?: ToolPickerPosition.POPUP
                onSettingsChanged(settings.copy(toolPickerPosition = position))
            }
            Spacer(Modifier.height(8.dp))
        }
    }
}

@Composable
private fun SettingsSwitchRow(title: String, checked: Boolean, testTag: String, onChange: (Boolean) -> Unit) {
    val colors = LocalEditorWindowColors.current
    Row(Modifier.fillMaxWidth().testTag(testTag), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(title, color = colors.foreground, modifier = Modifier.weight(1f),
            style = MaterialTheme.typography.bodyMedium)
        Switch(checked = checked, onCheckedChange = onChange)
    }
}

private data class DropdownOption(val key: String, val label: String)

@Composable
private fun SettingsDropdownRow(
    title: String, selected: String, testTag: String,
    options: List<DropdownOption>, onSelected: (String) -> Unit,
) {
    val colors = LocalEditorWindowColors.current
    var expanded by remember(testTag) { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, color = colors.foreground, style = MaterialTheme.typography.bodyMedium)
        Box(Modifier.fillMaxWidth()) {
            Surface(
                onClick = { expanded = true }, modifier = Modifier.fillMaxWidth().testTag(testTag),
                color = colors.actionSurface, contentColor = colors.foreground,
                shape = RoundedCornerShape(10.dp), border = BorderStroke(1.dp, colors.border),
            ) {
                Row(Modifier.padding(horizontal = 12.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(selected, modifier = Modifier.weight(1f), color = colors.foreground)
                    Text("⌄", color = colors.secondary)
                }
            }
            DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                options.forEach { option ->
                    DropdownMenuItem(text = { Text(option.label, color = colors.foreground) },
                        onClick = { expanded = false; onSelected(option.key) })
                }
            }
        }
    }
}
