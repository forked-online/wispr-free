package online.forked.wisprfree.dictation.ui

import android.view.HapticFeedbackConstants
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
        assertEquals(990f - 100 * density, slots[1].x, 0.5f)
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
        assertEquals(990f - 104 * density, slots[0].x, 0.5f)
        assertEquals(990f, slots[2].x, 0.5f)
        assertEquals(150 * density + 104 * density, slots[2].y, 0.5f)
        assertLabelsInside(slots)
    }

    @Test fun nearTheBottomNoSlotIsBelowTheIcon() {
        val cy = height - 150 * density
        val slots = menuLayout(90f, cy, width, height, density, labels)
        slots.forEach { assertTrue(it.y <= cy + 0.5f && it.labelY <= cy + 0.5f) }
        assertEquals(cy - 104 * density, slots[0].y, 0.5f)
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
        assertEquals(109 * density, kotlin.math.hypot(corner[0].x - 990f, corner[0].y - 150 * density), 0.5f)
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

    @Test fun pillColumnSitsBesideTheOptionThatOpenedIt() {
        val two = listOf(260f, 300f)
        val optionX = 990f - 100 * density
        val pills = pillColumn(optionX, 1100f, 990f, width, height, density, two)
        assertPillsOnScreen(pills, two)
        pills.forEach { assertEquals(optionX - 34 * density, it.x + it.width / 2, 0.5f) }
        assertEquals(1100f, (pills[0].y + pills[1].y) / 2, 0.5f)
        val leftX = 90f + 100 * density
        val left = pillColumn(leftX, 1100f, 90f, width, height, density, two)
        left.forEach { assertEquals(leftX + 34 * density, it.x - it.width / 2, 0.5f) }
    }

    @Test fun pillColumnIsKeptSixDpInsideTheScreen() {
        val wide = listOf(900f)
        val pill = pillColumn(990f - 100 * density, 1100f, 990f, width, height, density, wide).single()
        assertEquals(6 * density, pill.x - pill.width / 2, 0.5f)
        val mirrored = pillColumn(90f + 100 * density, 1100f, 90f, width, height, density, wide).single()
        assertEquals(width - 6 * density, mirrored.x + mirrored.width / 2, 0.5f)
    }

    @Test fun pillColumnStaysOnScreenNearTheTopAndBottomForTwoAndSixPills() {
        val six = listOf(260f, 300f, 200f, 420f, 380f, 240f)
        for (widths in listOf(listOf(260f, 300f), six)) {
            assertPillsOnScreen(pillColumn(690f, 20f, 990f, width, height, density, widths), widths)
            assertPillsOnScreen(pillColumn(390f, height - 20f, 90f, width, height, density, widths), widths)
            assertPillsOnScreen(pillColumn(690f, 1100f, 990f, width, height, density, widths), widths)
        }
        val wide = listOf(width + 100f)
        val clamped = pillColumn(690f, 1100f, 990f, width, height, density, wide).single()
        assertEquals(width / 2f, clamped.x, 0.5f)
    }

    @Test fun pillAtHitsAPillAndItsMargin() {
        val pills = listOf(Pill(500f, 1000f, 300f), Pill(500f, 1000f + 46 * density, 300f))
        assertEquals(0, pillAt(500f + 150f + 5 * density, 1000f, pills, density))
        assertEquals(1, pillAt(400f, 1000f + 46 * density + 20 * density, pills, density))
        assertEquals(null, pillAt(500f + 150f + 8 * density, 1000f, pills, density))
        assertEquals(null, pillAt(500f, 1000f - 24 * density, pills, density))
    }

    @Test fun arcKeepsNeighboursAtLeast56DpApartForTwoToFiveOptions() {
        val places = listOf(990f to 1100f, 90f to 1100f, 990f to 150 * density, 90f to height - 150 * density)
        for (count in 2..5) for ((cx, cy) in places) {
            val slots = menuLayout(cx, cy, width, height, density, List(count) { 200f })
            assertEquals(count, slots.size)
            slots.zipWithNext().forEach { (a, b) ->
                val gap = kotlin.math.hypot(a.x - b.x, a.y - b.y)
                assertTrue("$count at ($cx, $cy): ${gap / density} dp", gap >= 56 * density - 0.5f)
            }
            val middle = cy == 1100f
            val radius = kotlin.math.hypot(slots[0].x - cx, slots[0].y - cy) / density
            assertTrue("$count at ($cx, $cy): radius $radius", radius >= (if (middle) 100f else 104f) - 0.1f)
        }
    }

    @Test fun fiveOptionsSpanSeventyDegreesEachWayInTheMiddleAndNinetyInACorner() {
        val five = List(5) { 200f }
        val middle = menuLayout(990f, 1100f, width, height, density, five)
        assertEquals(100 * density, kotlin.math.hypot(middle[0].x - 990f, middle[0].y - 1100f), 0.5f)
        assertEquals(1100f - 100 * density * kotlin.math.sin(Math.toRadians(70.0)).toFloat(), middle[0].y, 0.5f)
        assertEquals(1100f + 100 * density * kotlin.math.sin(Math.toRadians(70.0)).toFloat(), middle[4].y, 0.5f)
        val cy = 150 * density
        val corner = menuLayout(990f, cy, width, height, density, five)
        // 22.5° apart needs a 144 dp radius for a 56 dp chord.
        assertEquals(144 * density, kotlin.math.hypot(corner[0].x - 990f, corner[0].y - cy), 0.5f)
        assertEquals(cy, corner[0].y, 0.5f)
        assertEquals(990f, corner[4].x, 0.5f)
        val two = menuLayout(990f, 1100f, width, height, density, List(2) { 200f })
        assertEquals(1100f - 100 * density * kotlin.math.sin(Math.toRadians(25.0)).toFloat(), two[0].y, 0.5f)
    }

    @Test fun withAiWritingOffTheMenuHasOnlySpeechToTextAndModel() {
        assertEquals(listOf(MenuChoice.Mode(RewriteMode.Stt), MenuChoice.Model), menuChoices(aiOn = false))
        assertEquals(
            listOf(
                MenuChoice.Mode(RewriteMode.Generate),
                MenuChoice.Mode(RewriteMode.Polish),
                MenuChoice.Mode(RewriteMode.Stt),
                MenuChoice.Profile,
                MenuChoice.Model,
            ),
            menuChoices(aiOn = true),
        )
    }

    @Test fun aDownloadedVoiceAddsTheVoiceOptionLast() {
        assertEquals(menuChoices(aiOn = true) + MenuChoice.Voice, menuChoices(aiOn = true, hasVoices = true))
        assertEquals(6, menuChoices(aiOn = true, hasVoices = true).size)
        assertEquals(
            listOf(MenuChoice.Mode(RewriteMode.Stt), MenuChoice.Model, MenuChoice.Voice),
            menuChoices(aiOn = false, hasVoices = true),
        )
    }

    @Test fun sixOptionsKeepTheirDistanceAndStayOnTheScreen() {
        val six = List(6) { 200f }
        for (cx in listOf(90f, 990f)) for (cy in listOf(150 * density, 1100f, height - 150 * density)) {
            val slots = menuLayout(cx, cy, width, height, density, six)
            for (i in slots.indices) for (j in i + 1 until slots.size) {
                val gap = kotlin.math.hypot(slots[i].x - slots[j].x, slots[i].y - slots[j].y)
                assertTrue("($cx, $cy) $i and $j: ${gap / density} dp", gap >= 56 * density - 0.5f)
            }
            slots.forEach {
                // Half an option, 24 dp, on every side.
                assertTrue("($cx, $cy) $it", it.x in 24 * density..width - 24 * density)
                assertTrue("($cx, $cy) $it", it.y in 24 * density..height - 24 * density)
                assertTrue("label", it.labelX in 100 + margin - 0.01f..width - 100 - margin + 0.01f)
            }
        }
    }

    /** Codex's case: a phone on its side, 800 x 360 dp, with the bubble a little below the middle. */
    @Test fun sixOptionsFitInLandscapeBelowTheMiddle() =
        assertMenuFits(6, cx = 800 - 32f, cy = 190f, screenWidth = 800, screenHeight = 360)

    @Test fun everyMenuFitsWhereverTheBubbleIs() {
        for ((screenWidth, screenHeight) in listOf(800 to 360, 640 to 360, 360 to 733, 360 to 640)) {
            for (count in 2..6) for (cx in listOf(32f, screenWidth - 32f)) for (cy in 32..screenHeight - 32 step 4) {
                assertMenuFits(count, cx, cy.toFloat(), screenWidth, screenHeight)
            }
        }
    }

    /** In dp. An option is 48 dp wide and high, a label about 24 dp high. */
    private fun assertMenuFits(count: Int, cx: Float, cy: Float, screenWidth: Int, screenHeight: Int) {
        val slots = menuLayout(
            cx * density, cy * density, (screenWidth * density).toInt(), (screenHeight * density).toInt(), density,
            List(count) { 70 * density },
        ).map { MenuSlot(it.x / density, it.y / density, it.labelX / density, it.labelY / density) }
        val at = "$count at ($cx, $cy) of $screenWidth x $screenHeight"
        assertEquals(count, slots.size)
        slots.forEachIndexed { i, slot ->
            assertTrue("$at: option $i $slot", slot.x in 23.9f..screenWidth - 23.9f && slot.y in 23.9f..screenHeight - 23.9f)
            assertTrue("$at: label $i x $slot", slot.labelX in 35f..screenWidth - 35f)
            assertTrue("$at: label $i y $slot", slot.labelY in 11.9f..screenHeight - 11.9f)
        }
        for (i in slots.indices) for (j in i + 1 until slots.size) {
            val gap = kotlin.math.hypot(slots[i].x - slots[j].x, slots[i].y - slots[j].y)
            assertTrue("$at: $i and $j are $gap dp apart", gap >= 55.8f)
        }
    }

    @Test fun theVoiceColumnHasRoomForSpeedAndPreviewsAndKeepsTheVoiceInUse() {
        fun voices(count: Int, active: Int) = List(count) { VoiceChoice("$it", "Voice $it", "", it == active) }
        assertEquals(voices(4, 3), shownVoices(voices(4, 3), 4))
        assertEquals(listOf("0", "1", "2", "3"), shownVoices(voices(6, 1), 4).map { it.id })
        assertEquals(listOf("0", "1", "2", "5"), shownVoices(voices(6, 5), 4).map { it.id })
        assertEquals("none in use", listOf("0", "1", "2", "3"), shownVoices(voices(6, -1), 4).map { it.id })
    }

    @Test fun modelPillNoteShowsTimeAndTesting() {
        assertEquals("0.9 s", modelNote(ModelChoice("a", "A", "bird", testing = false, measuredMs = 900, active = false), "Testing"))
        assertEquals("1.2 s · Testing", modelNote(ModelChoice("a", "A", null, testing = true, measuredMs = 1150, active = false), "Testing"))
        assertEquals("Testing", modelNote(ModelChoice("a", "A", null, testing = true, measuredMs = null, active = false), "Testing"))
        assertEquals("", modelNote(ModelChoice("a", "A", null, testing = false, measuredMs = null, active = false), "Testing"))
        assertEquals("Ma", monogram("Many languages"))
        assertEquals("x", monogram(" x"))
    }

    @Test fun eachHapticMomentHasItsPulse() {
        assertEquals(HapticFeedbackConstants.VIRTUAL_KEY, hapticFor(HapticMoment.TOUCH, 34))
        assertEquals(HapticFeedbackConstants.LONG_PRESS, hapticFor(HapticMoment.MENU_OPENED, 34))
        assertEquals(HapticFeedbackConstants.CONFIRM, hapticFor(HapticMoment.PICKED, 33))
        assertEquals(HapticFeedbackConstants.CLOCK_TICK, hapticFor(HapticMoment.OPTION_CHANGED, 33))
        assertEquals(HapticFeedbackConstants.SEGMENT_TICK, hapticFor(HapticMoment.OPTION_CHANGED, 34))
    }
}
