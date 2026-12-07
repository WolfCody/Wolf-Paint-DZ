package com.dzekiwolf.wolfpaintdz.ui.editor

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.dzekiwolf.wolfpaintdz.R

/**
 * Compact tool dock for the canvas. It only exposes tools that are already backed
 * by BrushState and EditorViewModel; future tools should be added when implemented.
 */
@Composable
internal fun EditorToolRail(
    activeEraser: Boolean,
    onSelectBrush: () -> Unit,
    onSelectEraser: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier.testTag("editor_tool_rail"),
        color = EditorChromePalette.toolbar.copy(alpha = LocalEditorChromeOpacity.current),
        border = BorderStroke(1.dp, EditorChromePalette.border.copy(alpha = LocalEditorChromeOpacity.current * 0.9f)),
        shape = RoundedCornerShape(14.dp),
        shadowElevation = 6.dp,
    ) {
        Column(
            modifier = Modifier.padding(6.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            ToolRailButton(
                symbol = "✎",
                label = stringResource(R.string.brush_round),
                selected = !activeEraser,
                testTag = "editor_tool_brush",
                onClick = onSelectBrush,
            )
            ToolRailButton(
                symbol = "▱",
                label = stringResource(R.string.brush_eraser),
                selected = activeEraser,
                testTag = "editor_tool_eraser",
                onClick = onSelectEraser,
            )
        }
    }
}

@Composable
private fun ToolRailButton(
    symbol: String,
    label: String,
    selected: Boolean,
    testTag: String,
    onClick: () -> Unit,
) {
    Surface(
        modifier = Modifier.size(48.dp),
        color = if (selected) EditorChromePalette.accentSurface.copy(alpha = LocalEditorChromeOpacity.current) else Color.Transparent,
        shape = RoundedCornerShape(10.dp),
    ) {
        IconButton(
            onClick = onClick,
            modifier = Modifier.semantics { contentDescription = label }.testTag(testTag),
        ) {
            Text(
                text = symbol,
                color = if (selected) EditorChromePalette.accentText else EditorChromePalette.foreground,
                style = MaterialTheme.typography.titleLarge,
            )
        }
    }
}
