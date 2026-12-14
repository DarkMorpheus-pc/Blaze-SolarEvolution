package tr.com.blazeos.firebond

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import tr.com.blazeos.firebond.ui.BlazeFireBondTheme
import tr.com.blazeos.firebond.ui.FireBondApp

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val deepLink = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.dataString
        setContent {
            BlazeFireBondTheme {
                FireBondApp(initialDeepLinkUri = deepLink)
            }
        }
    }
}
