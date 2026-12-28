import Foundation
import NetworkExtension
import OSLog

let log = Logger(subsystem: "com.useargus.dev.redirector", category: "extension")
let networkExtensionIdentifier = "com.useargus.dev.redirector.network-extension"

autoreleasepool {
    let version = Bundle.main.infoDictionary!["CFBundleShortVersionString"] as! String
    log.error("starting Argus redirector \(version, privacy: .public) system extension")
    log.debug("debug-level logging active")
    NEProvider.startSystemExtensionMode()
}

dispatchMain()
