package com.dzekiwolf.wolfpaintdz.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// Cool blue-grey graphite surfaces keep the app calm without using OLED black.
// Red is reserved for errors and the wolf's eyes, not selected UI controls.
private val GraphiteBlue = Color(0xFF1B2431)
private val SlateBlue = Color(0xFF253142)
private val SlateBlueHigh = Color(0xFF334154)
private val SoftBlue = Color(0xFF8EAFD2)
private val DeepBlue = Color(0xFF4D7198)
private val PaperBlue = Color(0xFFE8EEF5)
private val Madder = Color(0xFFFFB4AB)
private val MadderDeep = Color(0xFFB3261E)

private val DarkColors = darkColorScheme(
    primary = SoftBlue,
    onPrimary = Color(0xFF172334),
    primaryContainer = Color(0xFF354D68),
    onPrimaryContainer = Color(0xFFDCE8F4),
    background = GraphiteBlue,
    onBackground = Color(0xFFDDE6F0),
    surface = SlateBlue,
    onSurface = Color(0xFFDDE6F0),
    surfaceVariant = SlateBlueHigh,
    onSurfaceVariant = Color(0xFFB6C4D5),
    outline = Color(0xFF687C94),
    error = Madder,
    onError = Color(0xFF690005),
)

private val LightColors = lightColorScheme(
    primary = DeepBlue,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFD7E4F1),
    onPrimaryContainer = Color(0xFF243B54),
    background = PaperBlue,
    onBackground = Color(0xFF263548),
    surface = Color(0xFFF1F5FA),
    onSurface = Color(0xFF263548),
    surfaceVariant = Color(0xFFDDE6EF),
    onSurfaceVariant = Color(0xFF52657B),
    outline = Color(0xFF7B8DA1),
    error = MadderDeep,
    onError = Color.White,
)

@Composable
fun WolfPaintTheme(darkTheme: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = if (darkTheme) DarkColors else LightColors,
        content = content,
    )
}
