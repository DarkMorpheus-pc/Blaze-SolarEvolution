package tr.com.blazeos.firebond.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

object BlazeGlassColors {
    val CanvasBg = Color(0xFF0B0D14)
    val SurfaceGlass = Color(0xCC141926)
    val ElevatedGlass = Color(0xE01B2233)
    val BorderHairline = Color(0x28FFFFFF)
    val SolarAmber = Color(0xFFFF8A4C)
    val AuroraCyan = Color(0xFF38BDF8)
    val RoseFlare = Color(0xFFFB7185)
    val TextPrimary = Color(0xFFF5F7FB)
    val TextSecondary = Color(0xFFA0AEC0)
    val DangerBg = Color(0x33EF4444)
    val DangerFg = Color(0xFFFCA5A5)
}

private val FireBondDarkScheme = darkColorScheme(
    primary = BlazeGlassColors.SolarAmber,
    secondary = BlazeGlassColors.AuroraCyan,
    background = BlazeGlassColors.CanvasBg,
    surface = BlazeGlassColors.SurfaceGlass,
    onPrimary = Color(0xFF141824),
    onBackground = BlazeGlassColors.TextPrimary,
    onSurface = BlazeGlassColors.TextPrimary,
)

@Composable
fun BlazeFireBondTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = FireBondDarkScheme,
        content = content,
    )
}
