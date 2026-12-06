package com.dzekiwolf.wolfpaintdz.ui.editor

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.NativeEngine

@Composable
fun EditorScreen(
    handle: DocumentHandle,
    engine: NativeEngine,
    onBack: () -> Unit,
) {
    val vm: EditorViewModel = viewModel(factory = EditorViewModel.factory(handle))
    val state by vm.state.collectAsStateWithLifecycle()
    var canvasView by remember { mutableStateOf<CanvasSurfaceView?>(null) }
    var inputDispatcher by remember { mutableStateOf<InputDispatcher?>(null) }
    var touchDrawingEnabled by remember { mutableStateOf(true) }

    LaunchedEffect(state.redrawTick) { canvasView?.requestRedraw() }
    LaunchedEffect(touchDrawingEnabled) {
        inputDispatcher?.touchDrawingEnabled = touchDrawingEnabled
    }
    DisposableEffect(canvasView) {
        onDispose { canvasView?.destroy() }
    }

    Column(Modifier.fillMaxSize().background(Color(0xFF14161A))) {
        Row(
            Modifier.fillMaxWidth().height(48.dp).background(Color(0xFF1C1F25)).padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) { Text("←", color = Color.White) }
            TextButton(onClick = { touchDrawingEnabled = !touchDrawingEnabled }) {
                Text(
                    if (touchDrawingEnabled) "Finger draw" else "Finger pan",
                    color = Color.White,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            Spacer(Modifier.weight(1f))
            IconButton(onClick = { vm.undo() }) { Text("↩", color = Color.White) }
            IconButton(onClick = { vm.redo() }) { Text("↪", color = Color.White) }
        }

        Box(Modifier.weight(1f).fillMaxWidth()) {
            AndroidView(
                factory = { ctx ->
                    CanvasSurfaceView(ctx).also { view ->
                        view.engine = engine
                        view.documentHandle = handle
                        canvasView = view
                        val dispatcher = InputDispatcher(
                            engine = engine,
                            handle = handle,
                            onViewportChanged = vm::onViewportChanged,
                            touchDrawingEnabled = touchDrawingEnabled,
                        )
                        inputDispatcher = dispatcher
                        view.setOnTouchListener { _, event ->
                            val consumed = dispatcher.dispatch(event)
                            if (consumed) vm.redraw()
                            consumed
                        }
                    }
                },
                modifier = Modifier.fillMaxSize(),
            )
        }

        BottomBar(state.brush, onBrushChanged = vm::setBrush)
    }
}

@Composable
private fun BottomBar(brush: BrushState, onBrushChanged: (BrushState) -> Unit) {
    Surface(tonalElevation = 2.dp, color = Color(0xFF1C1F25)) {
        Row(
            Modifier.fillMaxWidth().height(60.dp).padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Size", color = Color.White, style = MaterialTheme.typography.labelSmall)
            Slider(
                value = brush.size,
                onValueChange = { onBrushChanged(brush.copy(size = it)) },
                valueRange = 1f..200f,
                modifier = Modifier.weight(1f),
            )
            Text("Opacity", color = Color.White, style = MaterialTheme.typography.labelSmall)
            Slider(
                value = brush.opacity,
                onValueChange = { onBrushChanged(brush.copy(opacity = it)) },
                valueRange = 0f..1f,
                modifier = Modifier.weight(1f),
            )
            Box(
                Modifier.size(32.dp).background(Color(brush.r / 255f, brush.g / 255f, brush.b / 255f)),
            )
            IconButton(onClick = { onBrushChanged(brush.copy(eraser = !brush.eraser)) }) {
                Text(if (brush.eraser) "🖌" else "⬜", color = Color.White)
            }
        }
    }
}
