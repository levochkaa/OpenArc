package com.levochkaa.openarc.ui.onboarding

import com.levochkaa.openarc.ui.onboarding.Onboarding.Step
import org.junit.Assert.assertEquals
import org.junit.Test

class OnboardingStepsTest {
    @Test
    fun aStepWithNothingToChooseIsLeftOut() {
        assertEquals(Step.entries, Onboarding.steps(hasIcons = true, canBeDefaultBrowser = true))
        assertEquals(
            listOf(Step.WELCOME, Step.TOUR, Step.SEARCH, Step.BLOCKING, Step.DONE),
            Onboarding.steps(hasIcons = false, canBeDefaultBrowser = false),
        )
    }
}
