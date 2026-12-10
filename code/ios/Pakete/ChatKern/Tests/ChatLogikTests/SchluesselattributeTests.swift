#if canImport(Security)
import Foundation
import Security
import XCTest
@testable import ChatLogik

/// Review „keys never leave the device“: the device key is Secure Enclave, `ThisDeviceOnly`, not synced.
final class SchluesselattributeTests: XCTestCase {
    func testGeraeteschluesselNurAufDiesemGeraet() throws {
        XCTAssertEqual(Schluesselattribute.zugriffsklasse as String,
                       kSecAttrAccessibleWhenUnlockedThisDeviceOnly as String)
        let zugriff = try XCTUnwrap(Schluesselattribute.zugriff())
        let a = Schluesselattribute.geraeteschluessel(kennung: Data("t".utf8), zugriff: zugriff)
        XCTAssertEqual(a[kSecAttrSynchronizable as String] as? Bool, false)
        XCTAssertEqual(a[kSecAttrTokenID as String] as? String, kSecAttrTokenIDSecureEnclave as String)
        let privat = try XCTUnwrap(a[kSecPrivateKeyAttrs as String] as? [String: Any])
        XCTAssertEqual(privat[kSecAttrIsPermanent as String] as? Bool, true)
        XCTAssertNotNil(privat[kSecAttrAccessControl as String])
        XCTAssertNil(privat[kSecAttrSynchronizable as String], "sync must not be re-enabled per key")
    }
}
#endif
