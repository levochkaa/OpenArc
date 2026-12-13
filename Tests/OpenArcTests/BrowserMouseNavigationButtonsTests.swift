// BrowserMouseNavigationButtonsTests.swift

import Testing

struct BrowserMouseNavigationButtonsTests {
    @Test func onlySideButtonsNavigate() {
        #expect(BrowserMouseNavigationButtons.direction(buttonNumber: 3) == false)
        #expect(BrowserMouseNavigationButtons.direction(buttonNumber: 4) == true)
        for button in [0, 1, 2, 5] {
            #expect(BrowserMouseNavigationButtons.direction(buttonNumber: button) == nil)
        }
    }
}
