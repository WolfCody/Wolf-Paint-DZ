package com.dzekiwolf.wolfpaintdz.ui.editor

import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class EditorViewModelKeyTest {
    @Test
    fun sameDocumentHandleProducesStableViewModelKey() {
        val handle = DocumentHandle((1L shl 32) or 7L)

        assertEquals(editorViewModelKey(handle), editorViewModelKey(handle))
    }

    @Test
    fun differentDocumentsGetDifferentViewModelKeys() {
        val first = DocumentHandle((1L shl 32) or 1L)
        val second = DocumentHandle((1L shl 32) or 2L)

        assertNotEquals(editorViewModelKey(first), editorViewModelKey(second))
    }

    @Test
    fun reusedRegistrySlotWithNewGenerationGetsANewViewModelKey() {
        val oldHandle = DocumentHandle((1L shl 32) or 1L)
        val newHandle = DocumentHandle((2L shl 32) or 1L)

        assertNotEquals(editorViewModelKey(oldHandle), editorViewModelKey(newHandle))
    }
}
