import XCTest
@testable import ChatLogik

final class KernTests: XCTestCase {
    func testVersion() { XCTAssertFalse(Kern.version().isEmpty) }
}
