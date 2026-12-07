package com.dzekiwolf.wolfpaintdz.ui.editor

import com.dzekiwolf.wolfpaintdz.core.RpxNativeException

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelProvider.AndroidViewModelFactory.Companion.APPLICATION_KEY
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.dzekiwolf.wolfpaintdz.WolfPaintApplication
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.EngineState
import com.dzekiwolf.wolfpaintdz.core.NativeEngine
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

data class LayerInfo(val id: Long, val name: String, val visible: Boolean, val opacity: Float, val locked: Boolean = false)

data class BrushState(
    val size: Float = 20f,
    val hardness: Float = 0.9f,
    val opacity: Float = 1f,
    val flow: Float = 1f,
    val r: Int = 0,
    val g: Int = 0,
    val b: Int = 0,
    val eraser: Boolean = false,
)

enum class EditorNotice { StrokeMemoryLimitExceeded, LayerLocked }

/**
 * Compose's default ViewModel key is the class name. Because AppNav swaps editor screens
 * inside one Activity ViewModelStore (without a Navigation back stack), every document
 * needs its own key. The Rust handle includes a generation, so a reused registry slot
 * cannot accidentally inherit the state of a previously closed document.
 */
internal fun editorViewModelKey(handle: DocumentHandle): String =
    "EditorViewModel:${handle.raw}"

data class EditorUiState(
    val layers: List<LayerInfo> = emptyList(),
    val activeLayerId: Long = -1L,
    val brush: BrushState = BrushState(),
    val canUndo: Boolean = false,
    val canRedo: Boolean = false,
    val redrawTick: Long = 0L,

    val inputNotice: EditorNotice? = null,)

class EditorViewModel(
    private val engine: NativeEngine,
    val handle: DocumentHandle,
) : ViewModel() {

    private val _state = MutableStateFlow(EditorUiState())
    val state: StateFlow<EditorUiState> = _state.asStateFlow()

    // Fast slider drags may produce dozens of values per second. Keep only the newest
    // pending brush state so slow JNI calls can never replay a queue of stale settings.
    private val brushUpdates = Channel<BrushState>(capacity = Channel.CONFLATED)
    private var nextLayerNumber = 2
    private val layerMutationMutex = Mutex()

    init {
        viewModelScope.launch(Dispatchers.Default) {
            for (brush in brushUpdates) {
                engine.brushSet(
                    handle,
                    brush.size,
                    brush.hardness,
                    brush.opacity,
                    brush.flow,
                    brush.r,
                    brush.g,
                    brush.b,
                    brush.eraser,
                )
            }
        }

        viewModelScope.launch(Dispatchers.Default) {
            val id = engine.addLayer(handle, "Layer 1")
            _state.update {
                it.copy(
                    layers = listOf(LayerInfo(id, "Layer 1", visible = true, opacity = 1f, locked = false)),
                    activeLayerId = id,
                )
            }
            brushUpdates.trySend(_state.value.brush)
            redraw()
        }
    }

    // ── Brush ──────────────────────────────────────────────────────────────────

    fun setBrush(brush: BrushState) {
        val safe = brush.copy(
            size = brush.size.coerceIn(1f, 1000f),
            hardness = brush.hardness.coerceIn(0f, 1f),
            opacity = brush.opacity.coerceIn(0f, 1f),
            flow = brush.flow.coerceIn(0f, 1f),
            r = brush.r.coerceIn(0, 255),
            g = brush.g.coerceIn(0, 255),
            b = brush.b.coerceIn(0, 255),
        )
        _state.update { it.copy(brush = safe) }
        brushUpdates.trySend(safe)
    }

    // ── History ────────────────────────────────────────────────────────────────

    fun undo() = viewModelScope.launch(Dispatchers.Default) {
        if (engine.undo(handle)) redraw()
    }

    fun redo() = viewModelScope.launch(Dispatchers.Default) {
        if (engine.redo(handle)) redraw()
    }

    // ── Layers ─────────────────────────────────────────────────────────────────

    fun addLayer() = viewModelScope.launch(Dispatchers.Default) {
        layerMutationMutex.withLock {
            val name = "Layer ${nextLayerNumber++}"
            val id = engine.addLayer(handle, name)
            engine.setActiveLayer(handle, id)
            _state.update { s ->
                s.copy(
                    layers = s.layers + LayerInfo(id, name, visible = true, opacity = 1f, locked = false),
                    activeLayerId = id,
                )
            }
            redraw()
        }
    }

    fun removeLayer(id: Long) = viewModelScope.launch(Dispatchers.Default) {
        layerMutationMutex.withLock {
            val current = _state.value
            if (current.layers.size <= 1 || current.layers.none { it.id == id }) return@withLock

            engine.removeLayer(handle, id)
            val remaining = current.layers.filterNot { it.id == id }
            val nextActive = if (current.activeLayerId == id) remaining.last().id else current.activeLayerId
            if (current.activeLayerId == id) engine.setActiveLayer(handle, nextActive)
            _state.update { it.copy(layers = remaining, activeLayerId = nextActive) }
            redraw()
        }
    }

    fun setActiveLayer(id: Long) {
        viewModelScope.launch(Dispatchers.Default) {
            layerMutationMutex.withLock {
                if (_state.value.layers.none { it.id == id }) return@withLock
                engine.setActiveLayer(handle, id)
                _state.update { it.copy(activeLayerId = id) }
            }
        }
    }

    fun setLayerVisible(id: Long, visible: Boolean) {
        viewModelScope.launch(Dispatchers.Default) {
            layerMutationMutex.withLock {
                if (_state.value.layers.none { it.id == id }) return@withLock
                engine.setLayerVisible(handle, id, visible)
                _state.update { current ->
                    current.copy(layers = current.layers.map {
                        if (it.id == id) it.copy(visible = visible) else it
                    })
                }
                redraw()
            }
        }
    }

    fun setLayerOpacity(id: Long, opacity: Float) {
        val safeOpacity = opacity.coerceIn(0f, 1f)
        viewModelScope.launch(Dispatchers.Default) {
            layerMutationMutex.withLock {
                if (_state.value.layers.none { it.id == id }) return@withLock
                engine.setLayerOpacity(handle, id, safeOpacity)
                _state.update { current ->
                    current.copy(layers = current.layers.map {
                        if (it.id == id) it.copy(opacity = safeOpacity) else it
                    })
                }
                redraw()
            }
        }
    }

    fun setLayerLocked(id: Long, locked: Boolean) {
        viewModelScope.launch(Dispatchers.Default) {
            layerMutationMutex.withLock {
                if (_state.value.layers.none { it.id == id }) return@withLock
                engine.setLayerLocked(handle, id, locked)
                _state.update { current ->
                    current.copy(layers = current.layers.map {
                        if (it.id == id) it.copy(locked = locked) else it
                    })
                }
                redraw()
            }
        }
    }

    /** Updates UI state after the serialized input queue reports a successful native lock change. */
    fun confirmLayerLocked(id: Long, locked: Boolean) {
        viewModelScope.launch(Dispatchers.Default) {
            layerMutationMutex.withLock {
                if (_state.value.layers.none { it.id == id }) return@withLock
                _state.update { current ->
                    current.copy(layers = current.layers.map {
                        if (it.id == id) it.copy(locked = locked) else it
                    })
                }
                redraw()
            }
        }
    }

    fun renameLayer(id: Long, name: String) = viewModelScope.launch(Dispatchers.Default) {
        layerMutationMutex.withLock {
            if (_state.value.layers.none { it.id == id }) return@withLock
            engine.renameLayer(handle, id, name)
            val safeName = name.trim()
            _state.update { current ->
                current.copy(layers = current.layers.map {
                    if (it.id == id) it.copy(name = safeName) else it
                })
            }
            redraw()
        }
    }

    /**
     * Moves one stack position: +1 raises the layer, -1 lowers it.
     * The current index is read under the mutation lock, so rapid taps do not
     * reuse stale indices from an earlier Compose frame.
     */
    fun moveLayer(id: Long, delta: Int) = viewModelScope.launch(Dispatchers.Default) {
        layerMutationMutex.withLock {
            val current = _state.value
            val fromIndex = current.layers.indexOfFirst { it.id == id }
            if (fromIndex < 0 || delta !in -1..1 || delta == 0) return@withLock
            val targetIndex = fromIndex + delta
            if (targetIndex !in current.layers.indices) return@withLock

            engine.moveLayer(handle, id, targetIndex)
            val reordered = current.layers.toMutableList()
            val moved = reordered.removeAt(fromIndex)
            reordered.add(targetIndex, moved)
            _state.update { it.copy(layers = reordered) }
            redraw()
        }
    }

    // ── Redraw trigger ─────────────────────────────────────────────────────────

    fun redraw() {
        _state.update { it.copy(redrawTick = it.redrawTick + 1) }
    }

    fun onViewportChanged() = redraw()

    override fun onCleared() {
        brushUpdates.close()
        super.onCleared()
    }

    companion object {
        fun factory(handle: DocumentHandle): ViewModelProvider.Factory = viewModelFactory {
            initializer {
                val app = this[APPLICATION_KEY] as WolfPaintApplication
                val engine = (app.engineState as? EngineState.Ready)?.engine
                    ?: error("engine not ready")
                EditorViewModel(engine, handle)
            }
        }
    }
    fun handleInputError(error: Throwable) {
        when {
            error is RpxNativeException.ResourceLimit ->
                _state.update { it.copy(inputNotice = EditorNotice.StrokeMemoryLimitExceeded) }
            error is RpxNativeException.InvalidArgument &&
                error.message?.contains("locked", ignoreCase = true) == true ->
                _state.update { it.copy(inputNotice = EditorNotice.LayerLocked) }
        }
    }

    fun dismissInputNotice() {
        _state.update { it.copy(inputNotice = null) }
    }

}
