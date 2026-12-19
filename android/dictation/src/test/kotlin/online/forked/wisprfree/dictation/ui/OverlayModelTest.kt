package online.forked.wisprfree.dictation.ui

import online.forked.wisprfree.dictation.session.InsertProblem
import online.forked.wisprfree.dictation.session.Phase
import online.forked.wisprfree.dictation.session.RewriteMode
import online.forked.wisprfree.dictation.session.RewriteOutcome
import online.forked.wisprfree.dictation.session.SessionState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OverlayModelTest {
    @Test fun everyPhaseHasItsOverlay() {
        assertEquals(Overlay.Hidden, overlayFor(SessionState()))
        assertEquals(Overlay.Bubble(false), overlayFor(SessionState(focusedField = 1)))
        assertEquals(Overlay.Recording, overlayFor(SessionState(phase = Phase.Recording(1, 1))))
        assertEquals(Overlay.Busy, overlayFor(SessionState(phase = Phase.Transcribing(1, 1))))
        assertEquals(Overlay.Busy, overlayFor(SessionState(phase = Phase.Inserting(1))))
        assertEquals(Overlay.Menu, overlayFor(SessionState(phase = Phase.Choosing)))
        assertEquals(Overlay.Rewriting(RewriteMode.Generate), overlayFor(SessionState(phase = Phase.Rewriting(1, "spoken"), mode = RewriteMode.Generate)))
        assertEquals(Overlay.Bubble(true), overlayFor(SessionState(phase = Phase.Inserted(1))))
        val card = overlayFor(SessionState(phase = Phase.Fallback(1, "secret", InsertProblem.FIELD_GONE)))
        assertEquals(Overlay.Card(InsertProblem.FIELD_GONE, "secret"), card)
        assertEquals(
            Overlay.AiCard(RewriteOutcome("reply", null, ""), "Office", RewriteMode.Generate),
            overlayFor(SessionState(phase = Phase.AiResult(2, RewriteOutcome("reply", null, ""), RewriteMode.Generate, "Office"))),
        )
        assertFalse(card.toString().contains("secret"))
    }

    @Test fun positionStaysOnScreen() {
        assertEquals(950, topFor(0.5f, screenHeight = 2000, viewHeight = 100))
        assertEquals(1900, topFor(7f, screenHeight = 2000, viewHeight = 100))
        assertEquals(0, topFor(1f, screenHeight = 100, viewHeight = 200))
        assertEquals(0.5f, fractionFor(950, screenHeight = 2000, viewHeight = 100), 0.001f)
        assertEquals(0f, fractionFor(-20, screenHeight = 2000, viewHeight = 100), 0f)
        assertEquals(0f, fractionFor(5, screenHeight = 100, viewHeight = 100), 0f)
    }

    @Test fun draggedPositionSnapsToNearestSideAndClampsToScreen() {
        assertEquals(
            OverlayPosition(OverlaySide.LEFT, 0.5f),
            positionFor(left = 100, top = 950, screenWidth = 1000, screenHeight = 2000, viewWidth = 100, viewHeight = 100),
        )
        assertEquals(
            OverlayPosition(OverlaySide.RIGHT, 1f),
            positionFor(left = 900, top = 5000, screenWidth = 1000, screenHeight = 2000, viewWidth = 100, viewHeight = 100),
        )
        assertEquals(
            OverlayPosition(OverlaySide.LEFT, 0f),
            positionFor(left = -50, top = -20, screenWidth = 1000, screenHeight = 2000, viewWidth = 100, viewHeight = 100),
        )
        assertEquals(4, leftFor(OverlaySide.LEFT, screenWidth = 1000, viewWidth = 100, edgeInset = 4))
        assertEquals(896, leftFor(OverlaySide.RIGHT, screenWidth = 1000, viewWidth = 100, edgeInset = 4))
    }

    @Test fun savedPositionIsClampedAndRestoresOnChangedScreen() {
        val saved = OverlayPosition(OverlaySide.LEFT, 0.5f)
        assertEquals(saved, savedPosition(saved.side, saved.fraction))
        assertEquals(OverlayPosition(OverlaySide.RIGHT, 1f), savedPosition(OverlaySide.RIGHT, 2f))
        assertEquals(950, topFor(saved.fraction, screenHeight = 2000, viewHeight = 100))
        assertEquals(450, topFor(saved.fraction, screenHeight = 1000, viewHeight = 100))
    }

    private val width = 1080
    private val height = 2200
    private val density = 3f
    private val labels = listOf(250f, 200f, 420f)
    private val margin = 6 * density

    private fun assertLabelsInside(slots: List<MenuSlot>) = slots.forEachIndexed { i, slot ->
        assertTrue("label $i left", slot.labelX - labels[i] / 2 >= margin - 0.01f)
        assertTrue("label $i right", slot.labelX + labels[i] / 2 <= width - margin + 0.01f)
    }

    @Test fun menuOnTheRightMiddleOpensLeftInsideTheScreen() {
        val slots = menuLayout(990f, 1100f, width, height, density, labels)
        assertEquals(3, slots.size)
        slots.forEach { assertTrue(it.x < 990f && it.x > 0f && it.y > 0f && it.y < height) }
        assertEquals(990f - 86 * density, slots[1].x, 0.5f)
        assertEquals(1100f, slots[1].y, 0.5f)
        assertTrue(slots[0].y < 1100f && slots[2].y > 1100f)
        assertLabelsInside(slots)
    }

    @Test fun menuOnTheLeftIsMirrored() {
        val right = menuLayout(990f, 1100f, width, height, density, labels)
        val left = menuLayout(90f, 1100f, width, height, density, labels)
        left.zip(right).forEach { (l, r) ->
            assertTrue(l.x > 90f)
            assertEquals(l.x - 90f, 990f - r.x, 0.5f)
            assertEquals(r.y, l.y, 0.5f)
        }
        assertLabelsInside(left)
    }

    @Test fun nearTheTopNoSlotIsAboveTheIcon() {
        val slots = menuLayout(990f, 150 * density, width, height, density, labels)
        slots.forEach { assertTrue(it.y >= 150 * density - 0.5f && it.labelY >= 150 * density - 0.5f) }
        assertEquals(990f - 96 * density, slots[0].x, 0.5f)
        assertEquals(990f, slots[2].x, 0.5f)
        assertEquals(150 * density + 96 * density, slots[2].y, 0.5f)
        assertLabelsInside(slots)
    }

    @Test fun nearTheBottomNoSlotIsBelowTheIcon() {
        val cy = height - 150 * density
        val slots = menuLayout(90f, cy, width, height, density, labels)
        slots.forEach { assertTrue(it.y <= cy + 0.5f && it.labelY <= cy + 0.5f) }
        assertEquals(cy - 96 * density, slots[0].y, 0.5f)
        assertLabelsInside(slots)
    }

    @Test fun slotAtFindsTheNearestSlotWithinTheRadius() {
        val slots = listOf(MenuSlot(100f, 100f, 0f, 0f), MenuSlot(160f, 100f, 0f, 0f))
        assertEquals(0, slotAt(110f, 100f, slots, 34f))
        assertEquals(1, slotAt(135f, 100f, slots, 34f))
        assertEquals(null, slotAt(100f, 140f, slots, 34f))
        assertEquals(null, slotAt(300f, 300f, slots, 34f))
    }

    @Test fun fourSlotsDoNotOverlapAnywhere() {
        val four = listOf(250f, 200f, 420f, 220f)
        listOf(990f to 1100f, 90f to 1100f, 990f to 150 * density, 90f to height - 150 * density).forEach { (cx, cy) ->
            val slots = menuLayout(cx, cy, width, height, density, four)
            assertEquals(4, slots.size)
            for (i in slots.indices) for (j in i + 1 until slots.size) {
                val gap = kotlin.math.hypot(slots[i].x - slots[j].x, slots[i].y - slots[j].y)
                assertTrue("($cx, $cy) slots $i and $j are ${gap / density} dp apart", gap >= 52 * density)
            }
        }
        val middle = menuLayout(990f, 1100f, width, height, density, four)
        assertEquals(100 * density, kotlin.math.hypot(middle[0].x - 990f, middle[0].y - 1100f), 0.5f)
        val corner = menuLayout(990f, 150 * density, width, height, density, four)
        assertEquals(104 * density, kotlin.math.hypot(corner[0].x - 990f, corner[0].y - 150 * density), 0.5f)
    }

    private fun assertPillsOnScreen(pills: List<Pill>, widths: List<Float>) {
        assertEquals(widths.size, pills.size)
        pills.forEachIndexed { i, pill ->
            assertEquals(widths[i], pill.width, 0f)
            assertTrue("pill $i left", pill.x - pill.width / 2 >= 0f)
            assertTrue("pill $i right", pill.x + pill.width / 2 <= width)
            assertTrue("pill $i top", pill.y - 19 * density >= 0f)
            assertTrue("pill $i bottom", pill.y + 19 * density <= height)
        }
        pills.zipWithNext().forEach { (a, b) -> assertEquals(46 * density, b.y - a.y, 0.5f) }
    }

    @Test fun pillColumnSitsTowardTheMiddleLevelWithTheProfileOption() {
        val two = listOf(260f, 300f)
        val pills = pillColumn(990f, 1100f, width, height, density, two)
        assertPillsOnScreen(pills, two)
        pills.forEach { assertEquals(990f - 170 * density, it.x, 0.5f) }
        assertEquals(1100f, (pills[0].y + pills[1].y) / 2, 0.5f)
        val left = pillColumn(90f, 1100f, width, height, density, two)
        left.forEach { assertEquals(90f + 170 * density, it.x, 0.5f) }
    }

    @Test fun pillColumnStaysOnScreenNearTheTopAndBottomForTwoAndSixPills() {
        val six = listOf(260f, 300f, 200f, 420f, 380f, 240f)
        for (widths in listOf(listOf(260f, 300f), six)) {
            assertPillsOnScreen(pillColumn(990f, 20f, width, height, density, widths), widths)
            assertPillsOnScreen(pillColumn(90f, height - 20f, width, height, density, widths), widths)
            assertPillsOnScreen(pillColumn(990f, 1100f, width, height, density, widths), widths)
        }
        val wide = listOf(width + 100f)
        val clamped = pillColumn(990f, 1100f, width, height, density, wide).single()
        assertEquals(width / 2f, clamped.x, 0.5f)
    }

    @Test fun pillAtHitsAPillAndItsMargin() {
        val pills = listOf(Pill(500f, 1000f, 300f), Pill(500f, 1000f + 46 * density, 300f))
        assertEquals(0, pillAt(500f + 150f + 5 * density, 1000f, pills, density))
        assertEquals(1, pillAt(400f, 1000f + 46 * density + 20 * density, pills, density))
        assertEquals(null, pillAt(500f + 150f + 8 * density, 1000f, pills, density))
        assertEquals(null, pillAt(500f, 1000f - 24 * density, pills, density))
    }
}
