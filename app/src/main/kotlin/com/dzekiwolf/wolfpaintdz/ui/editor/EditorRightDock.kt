package com.dzekiwolf.wolfpaintdz.ui.editor

import android.graphics.Color as AndroidColor
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.dzekiwolf.wolfpaintdz.R
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.sin

/**
 * Persistent right-side controls for wide workspaces. All operations are delegated
 * to the existing view-model callbacks; this dock only owns presentation.
 */
@Composable
internal fun EditorRightDock(
    layers: List<LayerInfo>,
    activeLayerId: Long,
    brush: BrushState,
    onSelectLayer: (Long) -> Unit,
    onVisibilityChanged: (Long, Boolean) -> Unit,
    onLockChanged: (Long, Boolean) -> Unit,
    onOpacityChanged: (Long, Float) -> Unit,
    onAddLayer: () -> Unit,
    onOpenLayerManager: () -> Unit,
    onBrushChanged: (BrushState) -> Unit,
    onOpenColorSettings: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .width(224.dp)
            .heightIn(max = 680.dp)
            .verticalScroll(rememberScrollState())
            .testTag("editor_right_dock"),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        LayersDockPanel(
            layers = layers,
            activeLayerId = activeLayerId,
            onSelectLayer = onSelectLayer,
            onVisibilityChanged = onVisibilityChanged,
            onLockChanged = onLockChanged,
            onOpacityChanged = onOpacityChanged,
            onAddLayer = onAddLayer,
            onOpenLayerManager = onOpenLayerManager,
        )
        ColorDockPanel(
            brush = brush,
            onBrushChanged = onBrushChanged,
            onOpenColorSettings = onOpenColorSettings,
        )
    }
}

@Composable
private fun LayersDockPanel(
    layers: List<LayerInfo>,
    activeLayerId: Long,
    onSelectLayer: (Long) -> Unit,
    onVisibilityChanged: (Long, Boolean) -> Unit,
    onLockChanged: (Long, Boolean) -> Unit,
    onOpacityChanged: (Long, Float) -> Unit,
    onAddLayer: () -> Unit,
    onOpenLayerManager: () -> Unit,
) {
    Surface(
        modifier = Modifier.fillMaxWidth().testTag("editor_layers_dock"),
        color = EditorChromePalette.toolbar.copy(alpha = LocalEditorChromeOpacity.current),
        shape = RoundedCornerShape(16.dp),
        border = BorderStroke(1.dp, EditorChromePalette.border.copy(alpha = 0.9f * LocalEditorChromeOpacity.current)),
        shadowElevation = 5.dp,
    ) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = stringResource(R.string.layers_title),
                    modifier = Modifier.weight(1f),
                    color = EditorChromePalette.foreground,
                    fontWeight = FontWeight.SemiBold,
                    style = MaterialTheme.typography.titleSmall,
                )
                DockActionButton(
                    symbol = "⋯",
                    description = stringResource(R.string.action_layers),
                    testTag = "editor_manage_layers",
                    onClick = onOpenLayerManager,
                )
                DockActionButton(
                    symbol = "+",
                    description = stringResource(R.string.action_add_layer),
                    testTag = "editor_add_layer",
                    onClick = onAddLayer,
                )
            }
            HorizontalDivider(color = EditorChromePalette.border.copy(alpha = 0.8f))

            if (layers.isEmpty()) {
                Text(
                    text = stringResource(R.string.layers_empty),
                    color = EditorChromePalette.secondary,
                    style = MaterialTheme.typography.bodySmall,
                )
            } else {
                layers.asReversed().forEach { layer ->
                    val selected = layer.id == activeLayerId
                    val visibilityDescription = stringResource(
                        if (layer.visible) R.string.layer_hide else R.string.layer_show,
                    )
                    val lockDescription = stringResource(
                        if (layer.locked) R.string.layer_unlock else R.string.layer_lock,
                    )
                    Surface(
                        onClick = { onSelectLayer(layer.id) },
                        modifier = Modifier.fillMaxWidth().testTag("editor_layer_dock_item_${layer.id}"),
                        color = if (selected) {
                            EditorChromePalette.accentSurface.copy(alpha = LocalEditorChromeOpacity.current)
                        } else {
                            EditorChromePalette.actionSurface.copy(alpha = 0.72f * LocalEditorChromeOpacity.current)
                        },
                        shape = RoundedCornerShape(11.dp),
                        border = if (selected) {
                            BorderStroke(1.dp, EditorChromePalette.accent.copy(alpha = 0.72f * LocalEditorChromeOpacity.current))
                        } else {
                            BorderStroke(1.dp, EditorChromePalette.border.copy(alpha = 0.52f * LocalEditorChromeOpacity.current))
                        },
                    ) {
                        Row(
                            modifier = Modifier.height(48.dp).padding(horizontal = 3.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            IconButton(
                                onClick = { onVisibilityChanged(layer.id, !layer.visible) },
                                modifier = Modifier.size(40.dp).semantics {
                                    contentDescription = visibilityDescription
                                },
                            ) {
                                Text(
                                    text = if (layer.visible) "◉" else "○",
                                    color = if (layer.visible) EditorChromePalette.foreground else EditorChromePalette.secondary,
                                    fontSize = 17.sp,
                                )
                            }
                            Column(
                                modifier = Modifier.weight(1f).clickable { onSelectLayer(layer.id) }.padding(horizontal = 2.dp),
                                verticalArrangement = Arrangement.Center,
                            ) {
                                Text(
                                    text = layer.name,
                                    color = EditorChromePalette.foreground,
                                    style = MaterialTheme.typography.labelMedium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                if (selected || layer.locked) {
                                    Text(
                                        text = when {
                                            layer.locked -> stringResource(R.string.layer_locked_badge)
                                            else -> stringResource(R.string.editor_active_layer)
                                        },
                                        color = EditorChromePalette.secondary,
                                        style = MaterialTheme.typography.labelSmall,
                                        maxLines = 1,
                                    )
                                }
                            }
                            IconButton(
                                onClick = { onLockChanged(layer.id, !layer.locked) },
                                modifier = Modifier.size(40.dp).semantics {
                                    contentDescription = lockDescription
                                }.testTag("editor_layer_lock_${layer.id}"),
                            ) {
                                Text(
                                    text = if (layer.locked) "◆" else "◇",
                                    color = if (layer.locked) EditorChromePalette.accentText else EditorChromePalette.secondary,
                                    fontSize = 18.sp,
                                )
                            }
                        }
                    }
                }
                layers.firstOrNull { it.id == activeLayerId }?.let { active ->
                    LayerOpacityQuickControl(
                        layer = active,
                        onOpacityChanged = onOpacityChanged,
                    )
                }
            }
        }
    }
}

@Composable
private fun LayerOpacityQuickControl(
    layer: LayerInfo,
    onOpacityChanged: (Long, Float) -> Unit,
) {
    var opacity by remember(layer.id) { mutableFloatStateOf(layer.opacity) }
    LaunchedEffect(layer.opacity) { opacity = layer.opacity }

    Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = stringResource(R.string.layer_opacity),
                modifier = Modifier.weight(1f),
                color = EditorChromePalette.secondary,
                style = MaterialTheme.typography.labelSmall,
            )
            Text(
                text = "${(opacity * 100).toInt()}%",
                color = EditorChromePalette.foreground,
                style = MaterialTheme.typography.labelSmall,
            )
        }
        Slider(
            value = opacity,
            onValueChange = { opacity = it },
            onValueChangeFinished = { onOpacityChanged(layer.id, opacity) },
            valueRange = 0f..1f,
        )
    }
}

@Composable
private fun ColorDockPanel(
    brush: BrushState,
    onBrushChanged: (BrushState) -> Unit,
    onOpenColorSettings: () -> Unit,
) {
    val hex = "#%02X%02X%02X".format(brush.r, brush.g, brush.b)
    val color = Color(brush.r / 255f, brush.g / 255f, brush.b / 255f)

    Surface(
        modifier = Modifier.fillMaxWidth().testTag("editor_color_dock"),
        color = EditorChromePalette.toolbar.copy(alpha = LocalEditorChromeOpacity.current),
        shape = RoundedCornerShape(16.dp),
        border = BorderStroke(1.dp, EditorChromePalette.border.copy(alpha = 0.9f * LocalEditorChromeOpacity.current)),
        shadowElevation = 5.dp,
    ) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = stringResource(R.string.brush_color),
                    modifier = Modifier.weight(1f),
                    color = EditorChromePalette.foreground,
                    fontWeight = FontWeight.SemiBold,
                    style = MaterialTheme.typography.titleSmall,
                )
                DockActionButton(
                    symbol = "⋯",
                    description = stringResource(R.string.action_brush_settings),
                    testTag = "editor_more_color_settings",
                    onClick = onOpenColorSettings,
                )
            }
            HueSquareColorWheel(
                brush = brush,
                onBrushChanged = onBrushChanged,
                modifier = Modifier.align(Alignment.CenterHorizontally),
            )
            Row(
                modifier = Modifier.fillMaxWidth()
                    .clip(RoundedCornerShape(9.dp))
                    .background(EditorChromePalette.actionSurface.copy(alpha = LocalEditorChromeOpacity.current))
                    .padding(horizontal = 9.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Surface(
                    modifier = Modifier.size(22.dp),
                    color = color,
                    shape = CircleShape,
                    border = BorderStroke(1.dp, EditorChromePalette.border),
                ) {}
                Text(
                    text = hex,
                    modifier = Modifier.padding(start = 9.dp),
                    color = EditorChromePalette.foreground,
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.Medium,
                )
                Spacer(Modifier.weight(1f))
                Text(
                    text = stringResource(R.string.brush_color),
                    color = EditorChromePalette.secondary,
                    style = MaterialTheme.typography.labelSmall,
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                dockColorSwatches.forEachIndexed { index, swatch ->
                    val selected = brush.r == swatch.red && brush.g == swatch.green && brush.b == swatch.blue
                    Surface(
                        onClick = {
                            onBrushChanged(
                                brush.copy(
                                    r = swatch.red,
                                    g = swatch.green,
                                    b = swatch.blue,
                                    eraser = false,
                                ),
                            )
                        },
                        modifier = Modifier.size(25.dp).testTag("editor_color_swatch_$index")
                            .semantics { contentDescription = "Select color $index" },
                        color = Color(swatch.red / 255f, swatch.green / 255f, swatch.blue / 255f),
                        shape = CircleShape,
                        border = BorderStroke(
                            width = if (selected) 2.dp else 1.dp,
                            color = if (selected) EditorChromePalette.foreground else EditorChromePalette.border,
                        ),
                    ) {}
                }
            }
        }
    }
}

@Composable
private fun HueSquareColorWheel(
    brush: BrushState,
    onBrushChanged: (BrushState) -> Unit,
    modifier: Modifier = Modifier,
) {
    val hsv = remember(brush.r, brush.g, brush.b) {
        FloatArray(3).also { AndroidColor.RGBToHSV(brush.r, brush.g, brush.b, it) }
    }
    val hueColor = remember(hsv[0]) {
        val argb = AndroidColor.HSVToColor(floatArrayOf(hsv[0], 1f, 1f))
        Color(
            AndroidColor.red(argb) / 255f,
            AndroidColor.green(argb) / 255f,
            AndroidColor.blue(argb) / 255f,
        )
    }
    val currentColor = Color(brush.r / 255f, brush.g / 255f, brush.b / 255f)
    val wheelDescription = stringResource(R.string.editor_color_wheel_description)
    val latestBrush by rememberUpdatedState(brush)
    val latestOnBrushChanged by rememberUpdatedState(onBrushChanged)

    Canvas(
        modifier = modifier
            .size(152.dp)
            .semantics { contentDescription = wheelDescription }
            .testTag("editor_color_wheel")
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    var selectedBrush = latestBrush
                    fun applyPoint(position: Offset) {
                        val updated = brushAtPickerPoint(
                            brush = selectedBrush,
                            position = position,
                            width = this@pointerInput.size.width.toFloat(),
                            height = this@pointerInput.size.height.toFloat(),
                        )
                        if (updated != null) {
                            selectedBrush = updated
                            latestOnBrushChanged(updated)
                        }
                    }

                    applyPoint(down.position)
                    down.consume()
                    do {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull() ?: break
                        if (change.pressed) applyPoint(change.position)
                        change.consume()
                    } while (event.changes.any { it.pressed })
                }
            },
    ) {
        val side = min(size.width, size.height)
        val center = Offset(size.width / 2f, size.height / 2f)
        val ringStroke = side * 0.12f
        val ringRadius = side * 0.39f
        val squareHalf = side * 0.22f
        val squareTopLeft = Offset(center.x - squareHalf, center.y - squareHalf)
        val squareSize = androidx.compose.ui.geometry.Size(squareHalf * 2f, squareHalf * 2f)
        val squareRect = Rect(squareTopLeft, squareSize)
        val spectrum = listOf(
            Color(0xFFE66E72),
            Color(0xFFE6A56E),
            Color(0xFFE5D77C),
            Color(0xFF91BE91),
            Color(0xFF71B7C4),
            Color(0xFF7F91C7),
            Color(0xFFB18BC4),
            Color(0xFFD27FA2),
            Color(0xFFE66E72),
        )

        drawCircle(
            brush = Brush.sweepGradient(spectrum, center = center),
            radius = ringRadius,
            center = center,
            style = Stroke(width = ringStroke),
        )
        drawRect(
            brush = Brush.horizontalGradient(
                colors = listOf(Color.White, hueColor),
                startX = squareRect.left,
                endX = squareRect.right,
            ),
            topLeft = squareTopLeft,
            size = squareSize,
        )
        drawRect(
            brush = Brush.verticalGradient(
                colors = listOf(Color.Transparent, Color.Black),
                startY = squareRect.top,
                endY = squareRect.bottom,
            ),
            topLeft = squareTopLeft,
            size = squareSize,
        )
        drawRect(
            color = EditorChromePalette.border,
            topLeft = squareTopLeft,
            size = squareSize,
            style = Stroke(width = 1.dp.toPx()),
        )

        val squareMarker = Offset(
            x = squareRect.left + hsv[1] * squareRect.width,
            y = squareRect.top + (1f - hsv[2]) * squareRect.height,
        )
        drawCircle(Color.Black.copy(alpha = 0.72f), radius = 7.dp.toPx(), center = squareMarker)
        drawCircle(Color.White, radius = 5.dp.toPx(), center = squareMarker)
        drawCircle(currentColor, radius = 3.dp.toPx(), center = squareMarker)

        val angle = hsv[0] * PI.toFloat() / 180f
        val hueMarker = Offset(
            x = center.x + cos(angle) * ringRadius,
            y = center.y + sin(angle) * ringRadius,
        )
        drawCircle(Color.Black.copy(alpha = 0.7f), radius = ringStroke * 0.36f, center = hueMarker)
        drawCircle(Color.White, radius = ringStroke * 0.25f, center = hueMarker)
        drawCircle(hueColor, radius = ringStroke * 0.14f, center = hueMarker)
    }
}

private fun brushAtPickerPoint(
    brush: BrushState,
    position: Offset,
    width: Float,
    height: Float,
): BrushState? {
    if (width <= 0f || height <= 0f) return null

    val side = min(width, height)
    val center = Offset(width / 2f, height / 2f)
    val squareHalf = side * 0.22f
    val square = Rect(
        left = center.x - squareHalf,
        top = center.y - squareHalf,
        right = center.x + squareHalf,
        bottom = center.y + squareHalf,
    )
    val hsv = FloatArray(3)
    AndroidColor.RGBToHSV(brush.r, brush.g, brush.b, hsv)

    if (square.contains(position)) {
        hsv[1] = ((position.x - square.left) / square.width).coerceIn(0f, 1f)
        hsv[2] = (1f - (position.y - square.top) / square.height).coerceIn(0f, 1f)
    } else {
        val dx = position.x - center.x
        val dy = position.y - center.y
        val distance = hypot(dx, dy)
        val ringRadius = side * 0.39f
        val ringStroke = side * 0.12f
        if (abs(distance - ringRadius) > ringStroke * 0.72f) return null
        hsv[0] = ((atan2(dy, dx) * 180f / PI.toFloat()) + 360f) % 360f
    }

    val argb = AndroidColor.HSVToColor(hsv)
    return brush.copy(
        r = AndroidColor.red(argb),
        g = AndroidColor.green(argb),
        b = AndroidColor.blue(argb),
        eraser = false,
    )
}

@Composable
private fun DockActionButton(
    symbol: String,
    description: String,
    testTag: String,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        modifier = Modifier.size(36.dp)
            .semantics { contentDescription = description }
            .testTag(testTag),
        shape = RoundedCornerShape(10.dp),
        color = EditorChromePalette.actionSurface.copy(alpha = LocalEditorChromeOpacity.current),
        border = BorderStroke(1.dp, EditorChromePalette.border.copy(alpha = 0.68f * LocalEditorChromeOpacity.current)),
    ) {
        androidx.compose.foundation.layout.Box(
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = symbol,
                color = EditorChromePalette.foreground,
                fontSize = 18.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}

private data class DockColorSwatch(val red: Int, val green: Int, val blue: Int)

private val dockColorSwatches = listOf(
    DockColorSwatch(30, 34, 40),
    DockColorSwatch(230, 225, 215),
    DockColorSwatch(190, 91, 91),
    DockColorSwatch(207, 143, 86),
    DockColorSwatch(181, 165, 95),
    DockColorSwatch(112, 157, 126),
    DockColorSwatch(93, 155, 172),
    DockColorSwatch(100, 125, 179),
    DockColorSwatch(143, 121, 171),
    DockColorSwatch(183, 119, 151),
)
