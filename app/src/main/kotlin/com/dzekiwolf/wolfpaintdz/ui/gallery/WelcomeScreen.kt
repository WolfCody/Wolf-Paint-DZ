package com.dzekiwolf.wolfpaintdz.ui.gallery

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.dzekiwolf.wolfpaintdz.R

@Composable
fun WelcomeScreen(onOpenGallery: () -> Unit) {
    Box(Modifier.fillMaxSize().background(Color(0xFF0D4B91))) {
        Canvas(Modifier.fillMaxSize()) {
            val paintBlue = Color(0xFF1687FF)
            val top = Path().apply {
                moveTo(size.width * 0.79f, size.height * 0.02f)
                cubicTo(size.width * 0.68f, size.height * 0.12f, size.width * 0.90f, size.height * 0.14f, size.width * 0.77f, size.height * 0.24f)
                cubicTo(size.width * 0.73f, size.height * 0.18f, size.width * 0.88f, size.height * 0.10f, size.width * 0.84f, size.height * 0.04f)
            }
            drawPath(top, paintBlue, style = Stroke(width = size.width * 0.075f, cap = StrokeCap.Round))

            val right = Path().apply {
                moveTo(size.width * 0.82f, size.height * 0.39f)
                cubicTo(size.width * 0.69f, size.height * 0.47f, size.width * 0.63f, size.height * 0.54f, size.width * 0.61f, size.height * 0.62f)
                cubicTo(size.width * 0.76f, size.height * 0.57f, size.width * 0.77f, size.height * 0.48f, size.width * 0.88f, size.height * 0.43f)
            }
            drawPath(right, paintBlue, style = Stroke(width = size.width * 0.095f, cap = StrokeCap.Round))

            val lower = Path().apply {
                moveTo(-size.width * 0.06f, size.height * 0.76f)
                cubicTo(size.width * 0.21f, size.height * 0.70f, size.width * 0.33f, size.height * 0.78f, size.width * 0.58f, size.height * 0.75f)
                cubicTo(size.width * 0.79f, size.height * 0.73f, size.width * 0.90f, size.height * 0.79f, size.width * 1.08f, size.height * 0.72f)
            }
            drawPath(lower, paintBlue, style = Stroke(width = size.width * 0.18f, cap = StrokeCap.Round))
        }

        Column(
            modifier = Modifier.fillMaxSize().padding(horizontal = 24.dp, vertical = 48.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.weight(0.8f))
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                Canvas(Modifier.align(Alignment.CenterStart).offset(x = (-10).dp).size(26.dp)) {
                    val pointer = Path().apply {
                        moveTo(size.width, 0f)
                        lineTo(0f, size.height * 0.5f)
                        lineTo(size.width, size.height)
                        close()
                    }
                    drawPath(pointer, Color.White)
                }
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(24.dp),
                    color = Color.White,
                    shadowElevation = 6.dp,
                ) {
                    Text(
                        text = stringResource(R.string.welcome_title),
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 27.dp),
                        color = Color(0xFFE95C66),
                        fontSize = 31.sp,
                        fontWeight = FontWeight.SemiBold,
                        textAlign = TextAlign.Center,
                        maxLines = 1,
                    )
                }
            }
            Spacer(Modifier.weight(0.65f))
            OutlinedButton(onClick = onOpenGallery, modifier = Modifier.testTag("welcome_gallery")) {
                Icon(painterResource(R.drawable.ic_brush), contentDescription = null)
                Spacer(Modifier.width(10.dp))
                Text(stringResource(R.string.welcome_gallery), fontWeight = FontWeight.SemiBold)
            }
            Spacer(Modifier.weight(1.3f))
        }
    }
}
