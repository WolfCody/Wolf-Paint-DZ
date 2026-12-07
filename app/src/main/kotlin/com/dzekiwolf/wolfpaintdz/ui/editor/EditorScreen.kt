package com.dzekiwolf.wolfpaintdz.ui.editor

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.dzekiwolf.wolfpaintdz.R
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.DocumentMode
import com.dzekiwolf.wolfpaintdz.core.ImageImportDecoder
import com.dzekiwolf.wolfpaintdz.core.NativeEngine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private data class ActiveImageImportPreview(
    val displayName: String,
    val width: Int,
    val height: Int,
)

private enum class EditorPanel { NONE, TOOLS, BRUSH, BRUSH_LIBRARY, LAYERS, SETTINGS }

@Composable
fun EditorScreen(
    handle: DocumentHandle,
    engine: NativeEngine,
    onBack: () -> Unit,
) {
    // AppNav keeps the Activity ViewModelStore while swapping editor screens.
    // Scope the editor state to the generational Rust document handle so opening a
    // different document cannot reuse the previous document's ViewModel.
    val vm: EditorViewModel = viewModel(
        key = editorViewModelKey(handle),
        factory = EditorViewModel.factory(handle),
    )
    val state by vm.state.collectAsStateWithLifecycle()
    var canvasView by remember { mutableStateOf<CanvasSurfaceView?>(null) }
    var inputDispatcher by remember { mutableStateOf<InputDispatcher?>(null) }
    var touchDrawingEnabled by remember { mutableStateOf(true) }
    var activePanel by remember { mutableStateOf(EditorPanel.NONE) }
    val appContext = LocalContext.current.applicationContext
    val coroutineScope = rememberCoroutineScope()
    val latestImportDispatcher by rememberUpdatedState(inputDispatcher)
    val imageImportDecoder = remember { ImageImportDecoder() }
    var imageImportInProgress by remember(handle.raw) { mutableStateOf(false) }
    var activeImageImportPreview by remember(handle.raw) { mutableStateOf<ActiveImageImportPreview?>(null) }
    var imageImportError by remember(handle.raw) { mutableStateOf<String?>(null) }
    val imagePicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { selectedUri: Uri? ->
        if (selectedUri == null) {
            latestImportDispatcher?.drawingEnabled = true
        } else if (!imageImportInProgress && activeImageImportPreview == null) {
            imageImportInProgress = true
            imageImportError = null
            coroutineScope.launch {
                var nativeCommandPending = false
                try {
                    // OpenDocument grants access for this selection. The URI is not retained
                    // after decode, so a long-lived persistable URI grant is unnecessary.
                    val decoded = withContext(Dispatchers.IO) {
                        val displayName = resolveImageDisplayName(appContext.contentResolver, selectedUri)
                        Pair(
                            displayName,
                            imageImportDecoder.decode(appContext.contentResolver, selectedUri),
                        )
                    }
                    val image = decoded.second
                    val preview = ActiveImageImportPreview(
                        displayName = decoded.first,
                        width = image.width,
                        height = image.height,
                    )
                    val dispatcher = inputDispatcher
                    if (dispatcher == null) {
                        withContext(Dispatchers.Default) {
                            engine.beginImageImport(handle, image.width, image.height, image.rgba)
                        }
                        activeImageImportPreview = preview
                        vm.redraw()
                    } else {
                        nativeCommandPending = true
                        val accepted = dispatcher.beginImageImport(
                            image.width,
                            image.height,
                            image.rgba,
                        ) { error ->
                            coroutineScope.launch(Dispatchers.Main.immediate) {
                                nativeCommandPending = false
                                imageImportInProgress = false
                                if (error == null) {
                                    activeImageImportPreview = preview
                                    dispatcher.enableImageImportTransform { transformError ->
                                        if (transformError != null) {
                                            coroutineScope.launch(Dispatchers.Main.immediate) {
                                                imageImportError = transformError.message
                                                    ?.takeIf(String::isNotBlank)
                                                    ?: appContext.getString(R.string.image_import_generic_error)
                                            }
                                        }
                                    }
                                    vm.redraw()
                                } else {
                                    dispatcher.drawingEnabled = true
                                    imageImportError = error.message
                                        ?.takeIf(String::isNotBlank)
                                        ?: appContext.getString(R.string.image_import_generic_error)
                                }
                            }
                        }
                        if (!accepted) {
                            nativeCommandPending = false
                            dispatcher.drawingEnabled = true
                            throw IllegalStateException(appContext.getString(R.string.image_import_generic_error))
                        }
                    }
                } catch (cancelled: CancellationException) {
                    // Submit cleanup through the same FIFO queue. DisposableEffect also
                    // queues a final Cancel before closing the dispatcher.
                    withContext(NonCancellable + Dispatchers.Main.immediate) {
                        val dispatcher = latestImportDispatcher
                        if (dispatcher != null) {
                            dispatcher.cancelImageImport {}
                        } else {
                            withContext(NonCancellable + Dispatchers.Default) {
                                runCatching { engine.cancelImageImport(handle) }
                            }
                        }
                    }
                    throw cancelled
                } catch (error: Exception) {
                    imageImportError = error.message
                        ?.takeIf(String::isNotBlank)
                        ?: appContext.getString(R.string.image_import_generic_error)
                } finally {
                    if (!nativeCommandPending) {
                        imageImportInProgress = false
                        if (activeImageImportPreview == null) {
                            latestImportDispatcher?.drawingEnabled = true
                        }
                    }
                }
            }
        }
    }
    val settingsStore = remember(appContext) { EditorSettingsStore(appContext) }
    var editorSettings by remember(settingsStore) { mutableStateOf(settingsStore.load()) }
    val saveEditorSettings: (EditorSettings) -> Unit = { updated ->
        editorSettings = updated
        settingsStore.save(updated)
    }
    val openImagePicker: () -> Unit = {
        if (!imageImportInProgress && activeImageImportPreview == null) {
            val mode = try {
                engine.documentInfo(handle).mode
            } catch (error: Exception) {
                imageImportError = error.message
                    ?.takeIf(String::isNotBlank)
                    ?: appContext.getString(R.string.image_import_generic_error)
                null
            }
            when (mode) {
                DocumentMode.RASTER -> {
                    imageImportError = null
                    imagePicker.launch(arrayOf("image/*"))
                }
                DocumentMode.VECTOR -> {
                    imageImportError = appContext.getString(R.string.image_import_raster_only)
                }
                null -> Unit
            }
        }
    }
    val cancelImageImport: () -> Unit = {
        if (!imageImportInProgress && activeImageImportPreview != null) {
            imageImportInProgress = true
            val dispatcher = inputDispatcher
            if (dispatcher == null) {
                coroutineScope.launch {
                    try {
                        withContext(Dispatchers.Default) { engine.cancelImageImport(handle) }
                        activeImageImportPreview = null
                        latestImportDispatcher?.drawingEnabled = true
                        vm.redraw()
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (error: Exception) {
                        imageImportError = error.message
                            ?.takeIf(String::isNotBlank)
                            ?: appContext.getString(R.string.image_import_cancel_error)
                    } finally {
                        imageImportInProgress = false
                    }
                }
            } else {
                val accepted = dispatcher.cancelImageImport { error ->
                    coroutineScope.launch(Dispatchers.Main.immediate) {
                        imageImportInProgress = false
                        if (error == null) {
                            activeImageImportPreview = null
                            dispatcher.drawingEnabled = true
                            vm.redraw()
                        } else {
                            imageImportError = error.message
                                ?.takeIf(String::isNotBlank)
                                ?: appContext.getString(R.string.image_import_cancel_error)
                        }
                    }
                }
                if (!accepted) {
                    imageImportInProgress = false
                    imageImportError = appContext.getString(R.string.image_import_cancel_error)
                }
            }
        }
    }
    BackHandler(enabled = activeImageImportPreview != null && !imageImportInProgress) { cancelImageImport() }
    BackHandler(enabled = imageImportInProgress) {
        // Do not tear down the document during the synchronous native buffer copy.
    }

    val titleFallback = stringResource(R.string.editor_title)
    val documentTitle = remember(engine, handle.raw, titleFallback) {
        runCatching { engine.documentName(handle).trim() }
            .getOrNull()
            ?.takeIf { it.isNotEmpty() }
            ?: titleFallback
    }
    val currentBrushColor = Color(
        red = state.brush.r.coerceIn(0, 255) / 255f,
        green = state.brush.g.coerceIn(0, 255) / 255f,
        blue = state.brush.b.coerceIn(0, 255) / 255f,
    )

    LaunchedEffect(state.redrawTick) { canvasView?.requestRedraw() }
    LaunchedEffect(touchDrawingEnabled) {
        inputDispatcher?.touchDrawingEnabled = touchDrawingEnabled
    }
    LaunchedEffect(canvasView, editorSettings.interpolateWhenZooming, editorSettings.smallCanvasScalingMode) {
        canvasView?.apply {
            interpolateWhenZooming = editorSettings.interpolateWhenZooming
            pixelateSmallCanvas =
                editorSettings.smallCanvasScalingMode == SmallCanvasScalingMode.PIXELATE_SMALL_CANVAS
        }
    }
    // AndroidView.factory assigns these after the first composition. Keying cleanup
    // effects on either value would dispose the initial null effect as soon as the View
    // is created, closing the dispatcher and destroying the new SurfaceView before its
    // first frame can be posted.
    val latestCanvasView by rememberUpdatedState(canvasView)
    val latestInputDispatcher by rememberUpdatedState(inputDispatcher)
    val latestImageImportCleanupNeeded by rememberUpdatedState(
        imageImportInProgress || activeImageImportPreview != null,
    )
    // EditorViewModel creates the initial raster layer asynchronously. Do not accept
    // pointer input until it has published a valid active layer, otherwise an immediate
    // first stroke can reach Rust while DrawingSession.active_layer is still None.
    val latestInputReady = rememberUpdatedState(state.activeLayerId > 0L)
    DisposableEffect(Unit) {
        onDispose {
            if (latestImageImportCleanupNeeded) {
                // Queue Cancel after any in-flight Begin command, then close/drain the queue.
                latestInputDispatcher?.cancelImageImport {}
            }
            latestInputDispatcher?.close()
            latestCanvasView?.destroy()
        }
    }

    CompositionLocalProvider(LocalEditorChromeOpacity provides editorSettings.chromeOpacity) {
        BoxWithConstraints(
            Modifier.fillMaxSize()
                .background(EditorChromePalette.workspace)
                .statusBarsPadding()
                .navigationBarsPadding()
                .testTag("editor_screen_root"),
        ) {
            AndroidView(
                factory = { ctx ->
                    CanvasSurfaceView(ctx).also { view ->
                        view.engine = engine
                        view.documentHandle = handle
                        view.interpolateWhenZooming = editorSettings.interpolateWhenZooming
                        view.pixelateSmallCanvas =
                            editorSettings.smallCanvasScalingMode == SmallCanvasScalingMode.PIXELATE_SMALL_CANVAS
                        canvasView = view
                        val dispatcher = InputDispatcher(
                            engine = engine,
                            handle = handle,
                            // Pointer/viewport updates change only pixels. Request a coalesced
                            // SurfaceView frame directly instead of updating StateFlow and
                            // recomposing the entire editor for every native input batch.
                            onCanvasChanged = view::requestRedraw,
                            touchDrawingEnabled = touchDrawingEnabled,
                            onInputError = vm::handleInputError,
                            imageImportHandleHitRadiusPx = 28f * ctx.resources.displayMetrics.density,
                        )
                        inputDispatcher = dispatcher
                        view.setOnTouchListener { _, event ->
                            if (latestInputReady.value) dispatcher.dispatch(event) else true
                        }
                    }
                },
                modifier = Modifier.fillMaxSize().testTag("editor_canvas_host"),
            )
            EditorTopBar(
                title = documentTitle,
                brushColor = currentBrushColor,
                touchDrawingEnabled = touchDrawingEnabled,
                brushPanelOpen = activePanel == EditorPanel.BRUSH || activePanel == EditorPanel.BRUSH_LIBRARY,
                layersPanelOpen = activePanel == EditorPanel.LAYERS,
                onBack = {
                    when {
                        activeImageImportPreview != null -> cancelImageImport()
                        imageImportInProgress -> Unit
                        else -> onBack()
                    }
                },
                onToggleTouchMode = { touchDrawingEnabled = !touchDrawingEnabled },
                onOpenBrush = { activePanel = EditorPanel.BRUSH },
                onOpenLayers = { activePanel = EditorPanel.LAYERS },
                onOpenSettings = { activePanel = EditorPanel.SETTINGS },
                onUndo = {
                    val dispatcher = inputDispatcher
                    if (dispatcher != null) dispatcher.undo() else vm.undo()
                },
                onRedo = {
                    val dispatcher = inputDispatcher
                    if (dispatcher != null) dispatcher.redo() else vm.redo()
                },
                modifier = Modifier.align(Alignment.TopCenter),
            )
            EditorToolRail(
                activeEraser = state.brush.eraser,
                onSelectBrush = { vm.setBrush(state.brush.copy(eraser = false)) },
                onSelectEraser = { vm.setBrush(state.brush.copy(eraser = true)) },
                modifier = Modifier.align(Alignment.CenterStart)
                    .padding(start = 8.dp, top = 8.dp, bottom = 8.dp),
            )
            activeImageImportPreview?.let { preview ->
                Surface(
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(8.dp)
                        .widthIn(max = 340.dp)
                        .testTag("image_import_preview_controls"),
                    shape = RoundedCornerShape(16.dp),
                    color = EditorChromePalette.toolbar.copy(alpha = LocalEditorChromeOpacity.current),
                    contentColor = EditorChromePalette.foreground,
                    tonalElevation = 8.dp,
                    shadowElevation = 6.dp,
                ) {
                    Column(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                        verticalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        Text(
                            stringResource(R.string.image_import_preview_title),
                            style = MaterialTheme.typography.titleSmall,
                        )
                        Text(preview.displayName, style = MaterialTheme.typography.bodySmall)
                        Text(
                            stringResource(
                                R.string.image_import_dimensions,
                                preview.width,
                                preview.height,
                            ),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Text(
                            stringResource(R.string.image_import_transform_hint),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                        ) {
                            TextButton(
                                onClick = cancelImageImport,
                                enabled = !imageImportInProgress,
                            ) {
                                Text(stringResource(R.string.action_cancel_import))
                            }
                        }
                    }
                }
            }
            // The reference layout keeps layer and colour controls visible beside the
            // canvas on wide screens. Phones retain the existing modal-sheet workflow.
            if (maxWidth >= 560.dp) {
                EditorRightDock(
                    layers = state.layers,
                    activeLayerId = state.activeLayerId,
                    brush = state.brush,
                    onSelectLayer = vm::setActiveLayer,
                    onVisibilityChanged = vm::setLayerVisible,
                    onLockChanged = { layerId, locked ->
                        val dispatcher = inputDispatcher
                        if (dispatcher != null) {
                            dispatcher.setLayerLocked(layerId, locked) {
                                vm.confirmLayerLocked(layerId, locked)
                            }
                        } else {
                            vm.setLayerLocked(layerId, locked)
                        }
                    },
                    onOpacityChanged = vm::setLayerOpacity,
                    onAddLayer = vm::addLayer,
                    onOpenLayerManager = { activePanel = EditorPanel.LAYERS },
                    onBrushChanged = vm::setBrush,
                    onOpenColorSettings = { activePanel = EditorPanel.BRUSH },
                    modifier = Modifier.align(Alignment.CenterEnd)
                        .padding(end = 8.dp, top = 76.dp, bottom = 156.dp),
                )
            }
            if (state.inputNotice != null) {
                androidx.compose.material3.Snackbar(
                    modifier = Modifier.align(Alignment.BottomCenter)
                        .padding(start = 16.dp, end = 16.dp, bottom = 156.dp),
                    action = {
                        androidx.compose.material3.TextButton(onClick = vm::dismissInputNotice) {
                            Text(stringResource(R.string.action_done))
                        }
                    },
                ) {
                    Text(
                        when (state.inputNotice) {
                            EditorNotice.StrokeMemoryLimitExceeded -> stringResource(R.string.stroke_memory_limit_notice)
                            EditorNotice.LayerLocked -> stringResource(R.string.layer_locked_input_notice)
                            null -> ""
                        },
                    )
                }
            }
            QuickBrushBar(
                brush = state.brush,
                onBrushChanged = vm::setBrush,
                onOpenTools = { activePanel = EditorPanel.TOOLS },
                onOpenSettings = { activePanel = EditorPanel.BRUSH },
                onOpenBrushLibrary = { activePanel = EditorPanel.BRUSH_LIBRARY },
                onOpenLayers = { activePanel = EditorPanel.LAYERS },
                modifier = Modifier.align(Alignment.BottomCenter),
            )
        }
    }

    if (imageImportInProgress) {
        Dialog(onDismissRequest = {}) {
            Surface(
                color = EditorChromePalette.toolbar,
                contentColor = EditorChromePalette.foreground,
                shape = RoundedCornerShape(18.dp),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 24.dp, vertical = 20.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    CircularProgressIndicator()
                    Text(
                        stringResource(
                            if (activeImageImportPreview != null) {
                                R.string.image_import_cancelling
                            } else {
                                R.string.image_import_loading
                            },
                        ),
                    )
                }
            }
        }
    }

    imageImportError?.let { message ->
        AlertDialog(
            onDismissRequest = { imageImportError = null },
            title = { Text(stringResource(R.string.image_import_error_title)) },
            text = { Text(message) },
            confirmButton = {
                TextButton(onClick = { imageImportError = null }) {
                    Text(stringResource(R.string.action_done))
                }
            },
        )
    }

    CompositionLocalProvider(
        LocalEditorWindowColors provides editorSettings.windowColor.toPalette(),
        LocalEditorChromeOpacity provides editorSettings.chromeOpacity,
    ) {
        when (activePanel) {
            EditorPanel.TOOLS -> ToolSelectionSheet(
                brush = state.brush,
                fingerDrawingEnabled = touchDrawingEnabled,
                pickerPosition = editorSettings.toolPickerPosition,
                onBrushChanged = vm::setBrush,
                onFingerDrawingChanged = { touchDrawingEnabled = it },
                onImportImage = openImagePicker,
                importEnabled = !imageImportInProgress && activeImageImportPreview == null,
                onDismiss = { activePanel = EditorPanel.NONE },
            )
            EditorPanel.BRUSH -> BrushSettingsSheet(
                brush = state.brush,
                onBrushChanged = vm::setBrush,
                onDismiss = { activePanel = EditorPanel.NONE },
            )
            EditorPanel.BRUSH_LIBRARY -> BrushPresetLibrarySheet(
                brush = state.brush,
                onBrushChanged = vm::setBrush,
                onDismiss = { activePanel = EditorPanel.NONE },
            )
            EditorPanel.LAYERS -> LayerPanelSheet(
                layers = state.layers,
                activeLayerId = state.activeLayerId,
                onSelect = vm::setActiveLayer,
                onVisibilityChanged = vm::setLayerVisible,
                onOpacityChanged = vm::setLayerOpacity,
                onLockChanged = { layerId, locked ->
                    val dispatcher = inputDispatcher
                    if (dispatcher != null) {
                        dispatcher.setLayerLocked(layerId, locked) {
                            vm.confirmLayerLocked(layerId, locked)
                        }
                    } else {
                        vm.setLayerLocked(layerId, locked)
                    }
                },
                onRename = vm::renameLayer,
                onMove = vm::moveLayer,
                onAddLayer = vm::addLayer,
                onRemoveLayer = vm::removeLayer,
                onDismiss = { activePanel = EditorPanel.NONE },
            )
            EditorPanel.SETTINGS -> EditorSettingsSheet(
                settings = editorSettings,
                onSettingsChanged = saveEditorSettings,
                onDismiss = { activePanel = EditorPanel.NONE },
            )
            EditorPanel.NONE -> Unit
        }
    }
}

@Composable
private fun QuickBrushBar(
    brush: BrushState,
    onBrushChanged: (BrushState) -> Unit,
    onOpenTools: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenBrushLibrary: () -> Unit,
    onOpenLayers: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier.fillMaxWidth()
            .background(EditorChromePalette.toolbar.copy(alpha = LocalEditorChromeOpacity.current)),
    ) {
        // Match the supplied reference: two full-width horizontal slider rows,
        // with their numeric values at the left and +/- controls at the right.
        Row(
            Modifier.fillMaxWidth()
                .height(48.dp)
                .padding(start = 8.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "${brush.size} px",
                modifier = Modifier.width(72.dp),
                color = LocalEditorWindowColors.current.foreground,
                style = MaterialTheme.typography.labelSmall,
            )
            Slider(
                modifier = Modifier.weight(1f),
                value = brush.size,
                onValueChange = { onBrushChanged(brush.copy(size = it)) },
                valueRange = 1f..1000f,
            )
            IconButton(
                onClick = { onBrushChanged(brush.copy(size = (brush.size - 1f).coerceAtLeast(1f))) },
                modifier = Modifier.size(36.dp),
            ) { Text("−", color = LocalEditorWindowColors.current.foreground) }
            IconButton(
                onClick = { onBrushChanged(brush.copy(size = (brush.size + 1f).coerceAtMost(1000f))) },
                modifier = Modifier.size(36.dp),
            ) { Text("+", color = LocalEditorWindowColors.current.foreground) }
        }

        Row(
            Modifier.fillMaxWidth()
                .height(48.dp)
                .padding(start = 8.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "${(brush.opacity * 100).toInt()}%",
                modifier = Modifier.width(72.dp),
                color = LocalEditorWindowColors.current.foreground,
                style = MaterialTheme.typography.labelSmall,
            )
            Slider(
                modifier = Modifier.weight(1f),
                value = brush.opacity,
                onValueChange = { onBrushChanged(brush.copy(opacity = it)) },
                valueRange = 0f..1f,
            )
            IconButton(
                onClick = { onBrushChanged(brush.copy(opacity = (brush.opacity - 0.01f).coerceAtLeast(0f))) },
                modifier = Modifier.size(36.dp),
            ) { Text("−", color = LocalEditorWindowColors.current.foreground) }
            IconButton(
                onClick = { onBrushChanged(brush.copy(opacity = (brush.opacity + 0.01f).coerceAtMost(1f))) },
                modifier = Modifier.size(36.dp),
            ) { Text("+", color = LocalEditorWindowColors.current.foreground) }
        }

        HorizontalDivider(color = LocalEditorWindowColors.current.border.copy(alpha = 0.72f))

        Row(
            Modifier.fillMaxWidth()
                .height(52.dp)
                .padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            IconButton(onClick = { onBrushChanged(brush.copy(eraser = !brush.eraser)) }) {
                Text(if (brush.eraser) "▱" else "✎", color = LocalEditorWindowColors.current.foreground, style = MaterialTheme.typography.titleLarge)
            }
            IconButton(
                onClick = onOpenTools,
                modifier = Modifier.testTag("editor_action_tools"),
            ) {
                Text("☷", color = LocalEditorWindowColors.current.foreground, style = MaterialTheme.typography.titleLarge)
            }
            IconButton(
                onClick = onOpenBrushLibrary,
                modifier = Modifier.testTag("editor_brush_library_open").semantics {
                    contentDescription = "Brush profiles"
                },
            ) {
                Text("▥", color = LocalEditorWindowColors.current.foreground, style = MaterialTheme.typography.titleLarge)
            }
            Box(
                Modifier.size(30.dp)
                    .clip(CircleShape)
                    .background(brushColor(brush))
                    .border(1.dp, LocalEditorWindowColors.current.foreground.copy(alpha = 0.8f), CircleShape)
                    .clickable(onClick = onOpenSettings),
            )
            IconButton(onClick = onOpenSettings) {
                Text("◉", color = LocalEditorWindowColors.current.foreground, style = MaterialTheme.typography.titleMedium)
            }
            Spacer(Modifier.weight(1f))
            IconButton(onClick = onOpenLayers) {
                Text("▤", color = LocalEditorWindowColors.current.foreground, style = MaterialTheme.typography.titleLarge)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ToolSelectionSheet(
    brush: BrushState,
    fingerDrawingEnabled: Boolean,
    pickerPosition: ToolPickerPosition,
    onBrushChanged: (BrushState) -> Unit,
    onFingerDrawingChanged: (Boolean) -> Unit,
    onImportImage: () -> Unit,
    importEnabled: Boolean,
    onDismiss: () -> Unit,
) {
    val colors = LocalEditorWindowColors.current
    if (pickerPosition == ToolPickerPosition.POPUP) {
        Dialog(onDismissRequest = onDismiss) {
            Surface(
                modifier = Modifier.fillMaxWidth().padding(8.dp),
                color = colors.container,
                contentColor = colors.foreground,
                shape = RoundedCornerShape(18.dp),
                border = androidx.compose.foundation.BorderStroke(1.dp, colors.border),
                shadowElevation = 12.dp,
            ) {
                ToolSelectionContent(
                    brush = brush,
                    fingerDrawingEnabled = fingerDrawingEnabled,
                    onBrushChanged = onBrushChanged,
                    onFingerDrawingChanged = onFingerDrawingChanged,
                    onImportImage = onImportImage,
                    importEnabled = importEnabled,
                    onDismiss = onDismiss,
                )
            }
        }
    } else {
        ModalBottomSheet(
            onDismissRequest = onDismiss,
            containerColor = colors.container,
            contentColor = colors.foreground,
        ) {
            ToolSelectionContent(
                brush = brush,
                fingerDrawingEnabled = fingerDrawingEnabled,
                onBrushChanged = onBrushChanged,
                onFingerDrawingChanged = onFingerDrawingChanged,
                onImportImage = onImportImage,
                importEnabled = importEnabled,
                onDismiss = onDismiss,
            )
        }
    }
}

@Composable
private fun ToolSelectionContent(
    brush: BrushState,
    fingerDrawingEnabled: Boolean,
    onBrushChanged: (BrushState) -> Unit,
    onFingerDrawingChanged: (Boolean) -> Unit,
    onImportImage: () -> Unit,
    importEnabled: Boolean,
    onDismiss: () -> Unit,
) {
    val importImageDescription = stringResource(R.string.action_import_image)
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 18.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            stringResource(R.string.settings_tools_title),
            style = MaterialTheme.typography.titleLarge,
        )
        Text(
            stringResource(R.string.settings_drawing_tool),
            color = LocalEditorWindowColors.current.secondary,
            style = MaterialTheme.typography.labelMedium,
        )
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(
                selected = !brush.eraser,
                onClick = { onBrushChanged(brush.copy(eraser = false)); onDismiss() },
                label = { Text(stringResource(R.string.brush_round)) },
            )
            FilterChip(
                selected = brush.eraser,
                onClick = { onBrushChanged(brush.copy(eraser = true)); onDismiss() },
                label = { Text(stringResource(R.string.brush_eraser)) },
            )
        }
        HorizontalDivider(color = LocalEditorWindowColors.current.border.copy(alpha = 0.72f))
        Surface(
            onClick = {
                onDismiss()
                onImportImage()
            },
            enabled = importEnabled,
            modifier = Modifier
                .fillMaxWidth()
                .testTag("editor_action_import_image")
                .semantics {
                    contentDescription = importImageDescription
                },
            color = LocalEditorWindowColors.current.actionSurface,
            contentColor = LocalEditorWindowColors.current.foreground,
            shape = RoundedCornerShape(10.dp),
            border = androidx.compose.foundation.BorderStroke(1.dp, LocalEditorWindowColors.current.border),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("▧", style = MaterialTheme.typography.titleLarge)
                Text(stringResource(R.string.action_import_image), style = MaterialTheme.typography.bodyMedium)
            }
        }
        Text(
            stringResource(R.string.settings_finger_behavior),
            color = LocalEditorWindowColors.current.secondary,
            style = MaterialTheme.typography.labelMedium,
        )
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(
                selected = fingerDrawingEnabled,
                onClick = { onFingerDrawingChanged(true); onDismiss() },
                label = { Text(stringResource(R.string.action_finger_draw)) },
            )
            FilterChip(
                selected = !fingerDrawingEnabled,
                onClick = { onFingerDrawingChanged(false); onDismiss() },
                label = { Text(stringResource(R.string.action_finger_pan)) },
            )
        }
        Text(
            stringResource(R.string.settings_gesture_note),
            color = LocalEditorWindowColors.current.secondary,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BrushSettingsSheet(
    brush: BrushState,
    onBrushChanged: (BrushState) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = LocalEditorWindowColors.current.container,
        contentColor = LocalEditorWindowColors.current.foreground,
    ) {
        Column(
            Modifier.fillMaxWidth()
                .heightIn(max = 680.dp)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(stringResource(R.string.brush_settings), style = MaterialTheme.typography.titleLarge)
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.brush_tool), modifier = Modifier.weight(1f))
                FilterChip(
                    selected = !brush.eraser,
                    onClick = { onBrushChanged(brush.copy(eraser = false)) },
                    label = { Text(stringResource(R.string.brush_round)) },
                )
                Spacer(Modifier.width(8.dp))
                FilterChip(
                    selected = brush.eraser,
                    onClick = { onBrushChanged(brush.copy(eraser = true)) },
                    label = { Text(stringResource(R.string.brush_eraser)) },
                )
            }

            BrushSlider(
                title = stringResource(R.string.brush_size),
                value = brush.size,
                range = 1f..1000f,
                valueLabel = "${brush.size.toInt()} px",
                onValueChange = { onBrushChanged(brush.copy(size = it)) },
            )
            BrushSlider(
                title = stringResource(R.string.brush_hardness),
                value = brush.hardness,
                range = 0f..1f,
                valueLabel = "${(brush.hardness * 100).toInt()}%",
                onValueChange = { onBrushChanged(brush.copy(hardness = it)) },
            )
            BrushSlider(
                title = stringResource(R.string.brush_opacity),
                value = brush.opacity,
                range = 0f..1f,
                valueLabel = "${(brush.opacity * 100).toInt()}%",
                onValueChange = { onBrushChanged(brush.copy(opacity = it)) },
            )
            BrushSlider(
                title = stringResource(R.string.brush_flow),
                value = brush.flow,
                range = 0f..1f,
                valueLabel = "${(brush.flow * 100).toInt()}%",
                onValueChange = { onBrushChanged(brush.copy(flow = it)) },
            )

            HorizontalDivider(color = LocalEditorWindowColors.current.border.copy(alpha = 0.72f))
            Text(stringResource(R.string.brush_color), style = MaterialTheme.typography.titleMedium)
            ColorPalette(brush, onBrushChanged)

            RgbSlider(
                title = stringResource(R.string.color_red),
                value = brush.r,
                tint = Color.Red,
                onValueChange = { onBrushChanged(brush.copy(r = it)) },
            )
            RgbSlider(
                title = stringResource(R.string.color_green),
                value = brush.g,
                tint = Color.Green,
                onValueChange = { onBrushChanged(brush.copy(g = it)) },
            )
            RgbSlider(
                title = stringResource(R.string.color_blue),
                value = brush.b,
                tint = Color.Blue,
                onValueChange = { onBrushChanged(brush.copy(b = it)) },
            )
        }
    }
}

@Composable
private fun BrushSlider(
    title: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    valueLabel: String,
    onValueChange: (Float) -> Unit,
) {
    Column {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(title, modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Text(valueLabel, color = LocalEditorWindowColors.current.secondary, style = MaterialTheme.typography.labelMedium)
        }
        Slider(value = value, onValueChange = onValueChange, valueRange = range)
    }
}

@Composable
private fun RgbSlider(
    title: String,
    value: Int,
    tint: Color,
    onValueChange: (Int) -> Unit,
) {
    Column {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(title, modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
            Text(value.toString(), color = LocalEditorWindowColors.current.secondary, style = MaterialTheme.typography.labelSmall)
        }
        Slider(
            value = value.toFloat(),
            onValueChange = { onValueChange(it.toInt()) },
            valueRange = 0f..255f,
            colors = SliderDefaults.colors(
                thumbColor = tint,
                activeTrackColor = tint,
            ),
        )
    }
}

private data class PaletteColor(val r: Int, val g: Int, val b: Int)

private val dzpPalette = listOf(
    PaletteColor(0, 0, 0),
    PaletteColor(255, 255, 255),
    PaletteColor(220, 38, 38),
    PaletteColor(249, 115, 22),
    PaletteColor(234, 179, 8),
    PaletteColor(34, 197, 94),
    PaletteColor(6, 182, 212),
    PaletteColor(59, 130, 246),
    PaletteColor(139, 92, 246),
    PaletteColor(236, 72, 153),
    PaletteColor(120, 80, 55),
    PaletteColor(128, 128, 128),
)

@Composable
private fun ColorPalette(brush: BrushState, onBrushChanged: (BrushState) -> Unit) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        dzpPalette.forEach { swatch ->
            val selected = brush.r == swatch.r && brush.g == swatch.g && brush.b == swatch.b
            Box(
                Modifier.size(36.dp)
                    .clip(CircleShape)
                    .background(Color(swatch.r / 255f, swatch.g / 255f, swatch.b / 255f))
                    .border(
                        width = if (selected) 3.dp else 1.dp,
                        color = if (selected) LocalEditorWindowColors.current.foreground else LocalEditorWindowColors.current.secondary,
                        shape = CircleShape,
                    )
                    .clickable {
                        onBrushChanged(brush.copy(r = swatch.r, g = swatch.g, b = swatch.b, eraser = false))
                    },
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LayerPanelSheet(
    layers: List<LayerInfo>,
    activeLayerId: Long,
    onSelect: (Long) -> Unit,
    onVisibilityChanged: (Long, Boolean) -> Unit,
    onOpacityChanged: (Long, Float) -> Unit,
    onLockChanged: (Long, Boolean) -> Unit,
    onRename: (Long, String) -> Unit,
    onMove: (Long, Int) -> Unit,
    onAddLayer: () -> Unit,
    onRemoveLayer: (Long) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = LocalEditorWindowColors.current.container,
        contentColor = LocalEditorWindowColors.current.foreground,
    ) {
        Column(
            Modifier.fillMaxWidth()
                .heightIn(max = 620.dp)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.layers_title), modifier = Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                Button(onClick = onAddLayer) {
                    Text("+ ${stringResource(R.string.action_add_layer)}")
                }
            }

            if (layers.isEmpty()) {
                Text(stringResource(R.string.layers_empty), color = LocalEditorWindowColors.current.secondary)
            }

            layers.asReversed().forEach { layer ->
                val stackIndex = layers.indexOfFirst { it.id == layer.id }
                LayerRow(
                    layer = layer,
                    active = layer.id == activeLayerId,
                    canRemove = layers.size > 1,
                    canMoveUp = stackIndex < layers.lastIndex,
                    canMoveDown = stackIndex > 0,
                    onSelect = { onSelect(layer.id) },
                    onVisibilityChanged = { onVisibilityChanged(layer.id, it) },
                    onOpacityChanged = { onOpacityChanged(layer.id, it) },
                    onLockChanged = { onLockChanged(layer.id, it) },
                    onRename = { onRename(layer.id, it) },
                    onMoveUp = { onMove(layer.id, 1) },
                    onMoveDown = { onMove(layer.id, -1) },
                    onRemove = { onRemoveLayer(layer.id) },
                )
            }
        }
    }
}

@Composable
private fun LayerRow(
    layer: LayerInfo,
    active: Boolean,
    canRemove: Boolean,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onSelect: () -> Unit,
    onVisibilityChanged: (Boolean) -> Unit,
    onOpacityChanged: (Float) -> Unit,
    onLockChanged: (Boolean) -> Unit,
    onRename: (String) -> Unit,
    onMoveUp: () -> Unit,
    onMoveDown: () -> Unit,
    onRemove: () -> Unit,
) {
    var opacity by remember(layer.id) { mutableFloatStateOf(layer.opacity) }
    var showRename by remember(layer.id) { mutableStateOf(false) }
    var editedName by remember(layer.id) { mutableStateOf(layer.name) }
    val lockDescription = stringResource(if (layer.locked) R.string.layer_unlock else R.string.layer_lock)
    LaunchedEffect(layer.opacity) { opacity = layer.opacity }
    LaunchedEffect(layer.name) { editedName = layer.name }

    Surface(
        color = if (active) LocalEditorWindowColors.current.accentSurface else LocalEditorWindowColors.current.actionSurface,
        shape = RoundedCornerShape(12.dp),
    ) {
        Column(Modifier.fillMaxWidth().padding(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                TextButton(onClick = onSelect, modifier = Modifier.weight(1f)) {
                    Text(
                        layer.name +
                            (if (active) "  ✓" else "") +
                            (if (layer.locked) "  · ${stringResource(R.string.layer_locked_badge)}" else ""),
                        color = LocalEditorWindowColors.current.foreground,
                    )
                }
                IconButton(
                    onClick = { editedName = layer.name; showRename = true },
                    modifier = Modifier.size(40.dp),
                ) {
                    Text("✎", color = LocalEditorWindowColors.current.foreground)
                }
                IconButton(onClick = { onVisibilityChanged(!layer.visible) }) {
                    Text(if (layer.visible) "◉" else "○", color = LocalEditorWindowColors.current.foreground)
                }
                IconButton(
                    onClick = { onLockChanged(!layer.locked) },
                    modifier = Modifier.size(40.dp).semantics {
                        contentDescription = lockDescription
                    }.testTag("layer_lock_" + layer.id),
                ) {
                    Text(if (layer.locked) "🔒" else "🔓", color = if (layer.locked) LocalEditorWindowColors.current.accentText else LocalEditorWindowColors.current.foreground)
                }
                IconButton(onClick = onRemove, enabled = canRemove) {
                    Text("×", color = if (canRemove) LocalEditorWindowColors.current.foreground else LocalEditorWindowColors.current.secondary)
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.layer_order), style = MaterialTheme.typography.labelSmall)
                Spacer(Modifier.width(8.dp))
                IconButton(onClick = onMoveUp, enabled = canMoveUp, modifier = Modifier.size(36.dp)) {
                    Text("↑", color = if (canMoveUp) LocalEditorWindowColors.current.foreground else LocalEditorWindowColors.current.secondary)
                }
                IconButton(onClick = onMoveDown, enabled = canMoveDown, modifier = Modifier.size(36.dp)) {
                    Text("↓", color = if (canMoveDown) LocalEditorWindowColors.current.foreground else LocalEditorWindowColors.current.secondary)
                }
                Spacer(Modifier.weight(1f))
                Text(stringResource(R.string.layer_opacity), style = MaterialTheme.typography.labelSmall)
                Spacer(Modifier.width(8.dp))
                Text("${(opacity * 100).toInt()}%", color = LocalEditorWindowColors.current.secondary, style = MaterialTheme.typography.labelSmall)
            }
            Slider(
                value = opacity,
                onValueChange = { opacity = it },
                onValueChangeFinished = { onOpacityChanged(opacity) },
                valueRange = 0f..1f,
            )
        }
    }

    if (showRename) {
        AlertDialog(
            onDismissRequest = { showRename = false },
            title = { Text(stringResource(R.string.layer_rename_title)) },
            text = {
                OutlinedTextField(
                    value = editedName,
                    onValueChange = { editedName = it },
                    singleLine = true,
                    label = { Text(stringResource(R.string.field_name)) },
                    isError = editedName.trim().isEmpty() ||
                        editedName.trim().length > 128 ||
                        editedName.any { it.isISOControl() },
                )
            },
            confirmButton = {
                TextButton(
                    enabled = editedName.isNotBlank() &&
                        editedName.trim().length <= 128 &&
                        editedName.none { it.isISOControl() } &&
                        editedName.trim() != layer.name,
                    onClick = {
                        onRename(editedName)
                        showRename = false
                    },
                ) { Text(stringResource(R.string.action_done)) }
            },
            dismissButton = {
                TextButton(onClick = { showRename = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}

private fun resolveImageDisplayName(contentResolver: ContentResolver, uri: Uri): String {
    val providedName = runCatching {
        contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }
    }.getOrNull()
    return providedName?.takeIf(String::isNotBlank)
        ?: uri.lastPathSegment?.substringAfterLast('/')?.takeIf(String::isNotBlank)
        ?: "Image"
}

private fun brushColor(brush: BrushState): Color =
    Color(brush.r / 255f, brush.g / 255f, brush.b / 255f)
