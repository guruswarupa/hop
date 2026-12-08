package social.hop

import androidx.compose.foundation.layout.Column
import androidx.compose.material3.TextField
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import social.hop.ui.call.DismissKeyboardOnShow

/**
 * Regression: a call arriving while a chat composer had focus left the keyboard over the incoming
 * call's Accept/Decline buttons. The call screen must take focus away (and with it the IME).
 */
@RunWith(AndroidJUnit4::class)
class CallKeyboardTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun callScreenTakesFocusAwayFromAComposer() {
        var ringing by mutableStateOf(false)
        rule.setContent {
            var text by remember { mutableStateOf("") }
            Column {
                TextField(text, { text = it }, Modifier.testTag("composer"))
                if (ringing) DismissKeyboardOnShow()
            }
        }
        rule.onNodeWithTag("composer").performClick()
        rule.onNodeWithTag("composer").assertIsFocused()
        ringing = true
        rule.waitForIdle()
        rule.onNodeWithTag("composer").assertIsNotFocused()
    }
}
