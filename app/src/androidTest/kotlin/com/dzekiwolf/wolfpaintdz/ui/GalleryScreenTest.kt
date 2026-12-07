package com.dzekiwolf.wolfpaintdz.ui

import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import com.dzekiwolf.wolfpaintdz.MainActivity
import org.junit.Rule
import org.junit.Test

/** End-to-end gallery flow: welcome -> create -> select -> close. */
class GalleryScreenTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    @Test
    fun welcomeGridCreatesAndClosesLargeRasterDocument() {
        rule.onNodeWithTag("welcome_gallery").performClick()
        rule.onNodeWithTag("engine_status").assertExists()
        rule.onNodeWithTag("new_document_fab").performClick()
        rule.onNodeWithTag("preset_8000").performClick()
        rule.onNodeWithTag("dialog_create").performClick()

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithTag("document_card").fetchSemanticsNodes().isNotEmpty()
        }
        rule.onAllNodesWithTag("document_card").assertCountEquals(1)

        rule.onNodeWithTag("select_documents").performClick()
        rule.onNodeWithTag("document_card").performClick()
        rule.onNodeWithTag("close_document").performClick()
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithTag("document_card").fetchSemanticsNodes().isEmpty()
        }
        rule.onNodeWithTag("empty_state").assertExists()
    }
}
