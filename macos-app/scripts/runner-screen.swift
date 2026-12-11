// Gives GitHub's runner a screen that the app's window fits on, which the UI
// tests need (`.github/workflows/uitest.yml`). Not for a person's Mac.
import CoreGraphics
import Foundation

let display = CGMainDisplayID()
let options = [kCGDisplayShowDuplicateLowResolutionModes: true] as CFDictionary
let modes = (CGDisplayCopyAllDisplayModes(display, options) as? [CGDisplayMode]) ?? []
for mode in modes {
    print("offered \(mode.width)x\(mode.height) points, \(mode.pixelWidth)x\(mode.pixelHeight) pixels")
}

// Room for the window (1440 by 860 points) and the menu bar. Two pixels to a
// point comes first, so that the pictures are sharp; then the smallest screen.
let roomy = modes.filter { $0.width >= 1600 && $0.height >= 1000 && $0.isUsableForDesktopGUI() }
let rank = { (mode: CGDisplayMode) in (mode.pixelWidth > mode.width ? 0 : 1, mode.width * mode.height) }
guard let wanted = roomy.min(by: { rank($0) < rank($1) }) else {
    print("no screen large enough is offered")
    exit(1)
}

var configuration: CGDisplayConfigRef?
CGBeginDisplayConfiguration(&configuration)
CGConfigureDisplayWithDisplayMode(configuration, display, wanted, nil)
guard CGCompleteDisplayConfiguration(configuration, .forSession) == .success else {
    print("the screen could not be changed")
    exit(1)
}
print("screen set to \(wanted.width)x\(wanted.height) points, \(wanted.pixelWidth)x\(wanted.pixelHeight) pixels")
