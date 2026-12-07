package com.dzekiwolf.wolfpaintdz.ui.editor

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.dzekiwolf.wolfpaintdz.R

/**
 * Editor-only chrome colours. The palette deliberately avoids OLED black,
 * pure-white labels and saturated neon borders to stay comfortable in long sessions.
 */
internal object EditorChromePalette {
    // Cool graphite-blue surfaces, intentionally muted for long drawing sessions.
    // Blue is an interaction accent, not a bright full-screen glow.
    val workspace = Color(0xFF252E3B)
    val toolbar = Color(0xFF2B3645)
    val actionSurface = Color(0xFF354255)
    val border = Color(0xFF4B5D73)
    val foreground = Color(0xFFDCE5EF)
    val secondary = Color(0xFFAAB9CB)
    val accent = Color(0xFF83A9D0)
    val accentSurface = Color(0xFF354B63)
    val accentText = Color(0xFFD2E2F2)
}

/**
 * Compact editor navigation. All controls delegate to the existing editor callbacks;
 * this component owns presentation only and never touches the canvas or native engine.
 */
@Composable
internal fun EditorTopBar(
    title: String,
    brushColor: Color,
    touchDrawingEnabled: Boolean,
    brushPanelOpen: Boolean,
    layersPanelOpen: Boolean,
    onBack: () -> Unit,
    onToggleTouchMode: () -> Unit,
    onOpenBrush: () -> Unit,
    onOpenLayers: () -> Unit,
    onUndo: () -> Unit,
    onRedo: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(EditorChromePalette.toolbar),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(60.dp)
                .padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            EditorTopBarButton(
                symbol = "←",
                description = stringResource(R.string.action_back),
                testTag = "editor_action_back",
                onClick = onBack,
            )

            Column(
                modifier = Modifier
                    .weight(1f)
                    .padding(horizontal = 4.dp),
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    text = title,
                    color = EditorChromePalette.foreground,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(
                        modifier = Modifier
                            .size(6.dp)
                            .clip(CircleShape)
                            .background(EditorChromePalette.accent),
                    )
                    Spacer(Modifier.width(5.dp))
                    Text(
                        text = "OFFLINE",
                        color = EditorChromePalette.secondary,
                        fontSize = 9.sp,
                        letterSpacing = 0.9.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                    )
                }
            }

            EditorTopBarButton(
                symbol = "↶",
                description = stringResource(R.string.action_undo),
                testTag = "editor_action_undo",
                onClick = onUndo,
            )
            EditorTopBarButton(
                symbol = "↷",
                description = stringResource(R.string.action_redo),
                testTag = "editor_action_redo",
                onClick = onRedo,
            )
            EditorTopBarButton(
                symbol = "",
                indicatorColor = brushColor,
                description = stringResource(R.string.action_brush_settings),
                selected = brushPanelOpen,
                testTag = "editor_action_brush",
                onClick = onOpenBrush,
            )
            EditorTopBarButton(
                symbol = if (touchDrawingEnabled) "✎" else "✋",
                description = stringResource(
                    if (touchDrawingEnabled) R.string.action_finger_draw else R.string.action_finger_pan,
                ),
                selected = touchDrawingEnabled,
                testTag = "editor_action_touch_mode",
                onClick = onToggleTouchMode,
            )
            EditorTopBarButton(
                symbol = "▤",
                description = stringResource(R.string.action_layers),
                selected = layersPanelOpen,
                testTag = "editor_action_layers",
                onClick = onOpenLayers,
            )
        }
        HorizontalDivider(
            color = EditorChromePalette.border.copy(alpha = 0.72f),
            thickness = 0.75.dp,
        )
    }
}

@Composable
private fun EditorTopBarButton(
    symbol: String,
    description: String,
    testTag: String,
    selected: Boolean = false,
    indicatorColor: Color? = null,
    onClick: () -> Unit,
) {
    val buttonColor = if (selected) {
        EditorChromePalette.accentSurface
    } else {
        EditorChromePalette.actionSurface
    }
    val contentColor = if (selected) {
        EditorChromePalette.accentText
    } else {
        EditorChromePalette.foreground
    }
    val outlineColor = if (selected) {
        EditorChromePalette.accent.copy(alpha = 0.58f)
    } else {
        EditorChromePalette.border.copy(alpha = 0.78f)
    }

    Surface(
        onClick = onClick,
        modifier = Modifier
            .size(42.dp)
            .semantics { contentDescription = description }
            .testTag(testTag),
        shape = RoundedCornerShape(12.dp),
        color = buttonColor,
        contentColor = contentColor,
        border = BorderStroke(1.dp, outlineColor),
    ) {
        Box(
            modifier = Modifier.fillMaxSize(),
            contentAlignment = Alignment.Center,
        ) {
            if (indicatorColor != null) {
                Surface(
                    modifier = Modifier.size(18.dp),
                    color = indicatorColor,
                    shape = CircleShape,
                    border = BorderStroke(1.dp, EditorChromePalette.foreground.copy(alpha = 0.86f)),
                ) {}
            } else {
                Text(
                    text = symbol,
                    color = contentColor,
                    style = MaterialTheme.typography.titleMedium,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}
