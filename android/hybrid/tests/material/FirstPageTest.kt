package exact.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The host draws the first page, and the uniform renderer takes it from there (LLP 1172.023.007 D17). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], manifest = Config.NONE)
class FirstPageTest {
    private val first = FirstPage()

    @Test fun thePageMovesOverOnceTheHostHasDrawnNothingForAWhile() {
        assertEquals(70, first.wait(now = 1030, drawn = 1000, scrolls = false))
        assertEquals("Its photographs came", 90, first.wait(now = 1100, drawn = 1090, scrolls = false))
        assertEquals(0, first.wait(now = 1190, drawn = 1090, scrolls = false))
    }

    @Test fun aPageThatNeverRestsMovesOverAfterASecond() {
        assertEquals(100, first.wait(now = 1000, drawn = 1000, scrolls = false))
        assertEquals(30, first.wait(now = 1970, drawn = 1969, scrolls = false))
        assertEquals(0, first.wait(now = 2000, drawn = 1999, scrolls = false))
    }

    @Test fun aPageThatScrollsStaysWithTheHost() {
        assertTrue(first.wait(now = 1000, drawn = 1000, scrolls = true) > 0)
        assertTrue(first.wait(now = 5000, drawn = 4990, scrolls = true) > 0)
        assertEquals(0, first.wait(now = 5100, drawn = 4990, scrolls = false))
    }

    private fun looksTheSame(change: SceneNode.() -> Unit): Boolean {
        val scene = SceneState()
        scene.nodes[1] = SceneNode(1)
        scene.nodes[2] = SceneNode(2).apply { parentId = 1; kind = KIND_TEXT }
        scene.nodes[3] = SceneNode(3).apply { parentId = 1 }.apply(change)
        return scene.looksTheSame()
    }

    private fun SceneNode.border(width: Float, colour: Int) {
        borderTop = width; borderRight = width; borderBottom = width; borderLeft = width
        borderColorTop = colour; borderColorRight = colour; borderColorBottom = colour; borderColorLeft = colour
    }

    @Test fun aPageWaitsForTheRendererWhereTheHostDrawsAnother() {
        assertTrue(looksTheSame { bgColor = -1; radiusTL = 4f; border(1f, -1) })
        assertFalse("Its sides differ", looksTheSame { border(1f, -1); borderLeft = 3f })
        assertFalse("Their colours do", looksTheSame { border(1f, -1); borderColorTop = 1 })
        assertTrue(looksTheSame { kind = KIND_TEXT; bgColor = -1 })
        assertFalse("A line under it", looksTheSame { kind = KIND_TEXT; textFlags = 4 })
        assertFalse("A line through it", looksTheSame { kind = KIND_TEXT; textFlags = 8 })
    }

    /** Android draws the letters of a font that the app brings from version 12 on. */
    @Test @Config(sdk = [30]) fun soDoesEveryPageWhereTheHostHasOnlyAndroidsFonts() {
        assertFalse(looksTheSame { bgColor = -1 })
    }

    @Test fun soDoesOneWithARunThatHasABoxOfItsOwn() {
        assertTrue(looksTheSame { parentId = 2; kind = KIND_TEXT })
        assertFalse(looksTheSame { parentId = 2; kind = KIND_TEXT; bgColor = -1 })
        assertFalse(looksTheSame { parentId = 2; kind = KIND_TEXT; border(1f, -1) })
        assertFalse("A picture among words", looksTheSame { parentId = 2; kind = KIND_IMAGE })
    }

    @Test fun soDoesOneWithAPictureThatTheHostPlacesElsewhere() {
        assertTrue(looksTheSame { kind = KIND_IMAGE; objectFit = FIT_COVER; radiusTL = 4f })
        assertTrue(looksTheSame { kind = KIND_IMAGE; objectFit = FIT_CONTAIN })
        assertFalse(looksTheSame { kind = KIND_IMAGE; objectFit = FIT_CONTAIN; radiusTL = 4f })
        assertFalse(looksTheSame { kind = KIND_IMAGE; border(1f, -1) })
    }
}
