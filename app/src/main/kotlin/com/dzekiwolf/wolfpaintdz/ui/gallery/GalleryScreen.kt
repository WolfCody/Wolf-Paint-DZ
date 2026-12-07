package com.dzekiwolf.wolfpaintdz.ui.gallery

import android.graphics.Bitmap
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import java.nio.ByteBuffer
import com.dzekiwolf.wolfpaintdz.R
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.DocumentMode

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GalleryScreen(
    onOpenEditor: (DocumentHandle) -> Unit,
    onBackToHome: () -> Unit,
    vm: GalleryViewModel = viewModel(factory = GalleryViewModel.Factory),
) {
    val state by vm.state.collectAsStateWithLifecycle()
    var infoCard by remember { mutableStateOf<DocumentCard?>(null) }
    val selectedCards = state.documents.filter { it.handle in state.selectedHandles }
    val canOpenSelected = selectedCards.size == 1 && selectedCards.single().info.mode == DocumentMode.RASTER

    LaunchedEffect(Unit) { vm.invalidateThumbnails() }

    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { TextButton(onClick = onBackToHome) { Text(stringResource(R.string.action_back)) } },
                title = {
                    Text(
                        if (state.isSelectionMode) stringResource(R.string.gallery_selected_count, selectedCards.size)
                        else stringResource(R.string.gallery_title_count, state.documents.size),
                    )
                },
                actions = {
                    TextButton(onClick = vm::toggleSelectionMode, modifier = Modifier.testTag("select_documents")) {
                        Text(stringResource(if (state.isSelectionMode) R.string.action_done else R.string.action_select))
                    }
                },
            )
        },
        bottomBar = {
            NavigationBar {
                NavigationBarItem(
                    selected = false, onClick = vm::showCreateDialog,
                    enabled = state.engine is EngineStatus.Ready,
                    modifier = Modifier.testTag("new_document_fab"),
                    icon = { Icon(painterResource(R.drawable.ic_add), null) },
                    label = { Text(stringResource(R.string.action_new_document), maxLines = 1) },
                )
                NavigationBarItem(
                    selected = false, onClick = { infoCard = selectedCards.singleOrNull() },
                    enabled = selectedCards.size == 1,
                    modifier = Modifier.testTag("document_info_action"),
                    icon = { Icon(painterResource(R.drawable.ic_info), null) },
                    label = { Text(stringResource(R.string.action_info), maxLines = 1) },
                )
                NavigationBarItem(
                    selected = false,
                    onClick = {
                        selectedCards.singleOrNull()?.let { card ->
                            if (card.info.mode == DocumentMode.RASTER) onOpenEditor(card.handle)
                        }
                    },
                    enabled = canOpenSelected,
                    modifier = Modifier.testTag("open_selected"),
                    icon = { Icon(painterResource(R.drawable.ic_open), null) },
                    label = { Text(stringResource(R.string.action_open), maxLines = 1) },
                )
                NavigationBarItem(
                    selected = false, onClick = vm::closeSelectedDocuments,
                    enabled = selectedCards.isNotEmpty(),
                    modifier = Modifier.testTag("close_document"),
                    icon = { Icon(painterResource(R.drawable.ic_close), null) },
                    label = { Text(stringResource(R.string.action_close_selected), maxLines = 1) },
                )
            }
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            EngineStatusRow(state.engine, state.documents.size)
            if (state.documents.isEmpty()) {
                EmptyState(state.engine is EngineStatus.Ready, vm::showCreateDialog)
            } else {
                LazyVerticalGrid(
                    columns = GridCells.Adaptive(minSize = 108.dp),
                    modifier = Modifier.fillMaxSize().testTag("gallery_grid"),
                    contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    items(state.documents, key = { it.handle.raw }, contentType = { "document" }) { card ->
                        DocumentTile(
                            card = card,
                            selected = card.handle in state.selectedHandles,
                            selectionMode = state.isSelectionMode,
                            onClick = {
                                if (state.isSelectionMode) vm.toggleDocumentSelection(card.handle)
                                else if (card.info.mode == DocumentMode.RASTER) onOpenEditor(card.handle)
                            },
                            onLongClick = { vm.toggleDocumentSelection(card.handle) },
                            onRequestThumbnail = { vm.requestThumbnail(card.handle) },
                        )
                    }
                }
            }
        }
    }

    if (state.isCreateDialogVisible) {
        NewDocumentDialog(
            isBusy = state.isBusy, error = state.createError,
            onDismiss = vm::dismissCreateDialog, onCreate = vm::createDocument,
        )
    }
    infoCard?.let { card -> DocumentInfoDialog(card, onDismiss = { infoCard = null }) }
}

@Composable
private fun EngineStatusRow(status: EngineStatus, openCount: Int) {
    val ready = status is EngineStatus.Ready
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).testTag("engine_status"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            Modifier.size(9.dp).clip(CircleShape)
                .background(if (ready) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error),
        )
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.gallery_local_count, openCount), style = MaterialTheme.typography.labelLarge)
            Text(
                when (status) {
                    is EngineStatus.Ready -> stringResource(R.string.engine_ready, status.version)
                    is EngineStatus.Failed -> stringResource(R.string.engine_failed, status.reason)
                },
                style = MaterialTheme.typography.bodySmall,
                color = if (ready) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error,
            )
        }
    }
}

@Composable
private fun EmptyState(engineReady: Boolean, onCreate: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 28.dp).padding(top = 52.dp).testTag("empty_state"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(painterResource(R.drawable.ic_brush), null, modifier = Modifier.size(42.dp), tint = MaterialTheme.colorScheme.primary)
        Text(stringResource(R.string.empty_title), style = MaterialTheme.typography.titleLarge)
        Text(
            stringResource(if (engineReady) R.string.empty_body else R.string.empty_body_engine_failed),
            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (engineReady) {
            Button(onClick = onCreate, modifier = Modifier.testTag("empty_create")) {
                Icon(painterResource(R.drawable.ic_add), null)
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.action_new_document))
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DocumentTile(
    card: DocumentCard, selected: Boolean, selectionMode: Boolean,
    onClick: () -> Unit, onLongClick: () -> Unit, onRequestThumbnail: () -> Unit,
) {
    LaunchedEffect(card.handle, card.thumbnailStatus) {
        if (card.thumbnailStatus == ThumbnailStatus.NotRequested) onRequestThumbnail()
    }

    Card(
        modifier = Modifier.fillMaxWidth()
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .testTag("document_card"),
        shape = RoundedCornerShape(12.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant),
    ) {
        Column {
            Box(
                Modifier.fillMaxWidth().aspectRatio(1f).background(MaterialTheme.colorScheme.surfaceVariant),
                contentAlignment = Alignment.Center,
            ) {
                val thumbnail = card.thumbnail
                if (thumbnail != null) {
                    val image = remember(thumbnail) {
                        Bitmap.createBitmap(thumbnail.width, thumbnail.height, Bitmap.Config.ARGB_8888).apply {
                            copyPixelsFromBuffer(ByteBuffer.wrap(thumbnail.rgba))
                        }.asImageBitmap()
                    }
                    Image(
                        bitmap = image,
                        contentDescription = stringResource(R.string.document_preview, card.name),
                        modifier = Modifier.fillMaxSize().padding(4.dp),
                        contentScale = ContentScale.Fit,
                    )
                } else {
                    Icon(painterResource(R.drawable.ic_brush), null, modifier = Modifier.size(30.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (card.thumbnailStatus == ThumbnailStatus.Loading) {
                        CircularProgressIndicator(Modifier.align(Alignment.BottomCenter).padding(8.dp).size(18.dp), strokeWidth = 2.dp)
                    }
                    if (card.thumbnailStatus == ThumbnailStatus.Failed || card.thumbnailStatus == ThumbnailStatus.Unsupported) {
                        Text(
                            stringResource(if (card.thumbnailStatus == ThumbnailStatus.Unsupported) R.string.thumbnail_vector else R.string.thumbnail_unavailable),
                            Modifier.align(Alignment.BottomCenter).padding(bottom = 6.dp),
                            style = MaterialTheme.typography.labelSmall, fontSize = 9.sp,
                        )
                    }
                }
                if (selected) {
                    Box(
                        Modifier.align(Alignment.TopEnd).padding(7.dp).size(26.dp).clip(CircleShape)
                            .background(MaterialTheme.colorScheme.primary),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text("✓", color = MaterialTheme.colorScheme.onPrimary, style = MaterialTheme.typography.labelLarge)
                    }
                } else if (selectionMode) {
                    Box(
                        Modifier.align(Alignment.TopEnd).padding(7.dp).size(24.dp).clip(CircleShape)
                            .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.85f)),
                    )
                }
            }
            Text(
                card.name,
                Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 6.dp),
                style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            Text(
                stringResource(R.string.document_dimensions, card.info.width, card.info.height),
                Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, bottom = 8.dp, top = 1.dp),
                style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun DocumentInfoDialog(card: DocumentCard, onDismiss: () -> Unit) {
    val info = card.info
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(card.name) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(stringResource(R.string.document_dimensions, info.width, info.height))
                Text(if (info.mode == DocumentMode.RASTER) stringResource(R.string.mode_raster) else stringResource(R.string.mode_vector))
                if (info.mode == DocumentMode.RASTER) {
                    Text(stringResource(R.string.document_allocated, info.tilesAllocated))
                    Text(stringResource(R.string.document_tiles, info.tilesX, info.tilesY, info.tilesTotal, info.tileSize))
                } else Text(stringResource(R.string.document_vector_note))
                Text(stringResource(R.string.document_local_note), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_done)) } },
    )
}
