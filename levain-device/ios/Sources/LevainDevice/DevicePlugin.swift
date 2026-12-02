import Security
import SwiftRs
import Tauri
import UIKit
import WebKit

class ShareArgs: Decodable {
  let text: String?
  let url: String?
  let title: String?
}

class SecretArgs: Decodable {
  let service: String
  let key: String
  let value: String?
}

class DevicePlugin: Plugin {
  // Tauri plugins finish setting up in `load(webview:)`, which runs when a
  // webview is created. A levain app draws with GPUI and has none, so this
  // hands them one, never shown, once every plugin is registered.
  @objc public func loadPlugins(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      let root =
        UIApplication.shared.connectedScenes
        .compactMap({ ($0 as? UIWindowScene)?.windows.first(where: { $0.isKeyWindow }) })
        .first?.rootViewController ?? UIViewController()
      Tauri.onWebviewCreated(webview: WKWebView(frame: .zero), viewController: root)
      invoke.resolve()
    }
  }

  // iOS has no back button.
  @objc public func interceptBack(_ invoke: Invoke) throws {
    invoke.resolve()
  }

  @objc public func share(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(ShareArgs.self)
    var items: [Any] = []
    if let text = args.text { items.append(text) }
    if let url = args.url.flatMap(URL.init(string:)) { items.append(url) }
    DispatchQueue.main.async {
      guard
        let root = UIApplication.shared.connectedScenes
          .compactMap({ ($0 as? UIWindowScene)?.windows.first(where: { $0.isKeyWindow }) })
          .first?.rootViewController
      else {
        invoke.reject("no window to share from")
        return
      }
      let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
      // iPad: anchored to the middle of the screen.
      sheet.popoverPresentationController?.sourceView = root.view
      sheet.popoverPresentationController?.sourceRect = CGRect(
        x: root.view.bounds.midX, y: root.view.bounds.midY, width: 0, height: 0)
      root.present(sheet, animated: true)
      invoke.resolve()
    }
  }

  private func query(_ args: SecretArgs) -> [String: Any] {
    return [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: args.service,
      kSecAttrAccount as String: args.key,
    ]
  }

  @objc public func secretSet(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(SecretArgs.self)
    SecItemDelete(query(args) as CFDictionary)
    var item = query(args)
    item[kSecValueData as String] = (args.value ?? "").data(using: .utf8)!
    item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    let status = SecItemAdd(item as CFDictionary, nil)
    if status == errSecSuccess {
      invoke.resolve()
    } else {
      invoke.reject("could not store the secret (\(status))")
    }
  }

  @objc public func secretGet(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(SecretArgs.self)
    var item = query(args)
    item[kSecReturnData as String] = true
    item[kSecMatchLimit as String] = kSecMatchLimitOne
    var found: AnyObject?
    let status = SecItemCopyMatching(item as CFDictionary, &found)
    if status == errSecItemNotFound {
      invoke.resolve(["value": NSNull()])
    } else if status == errSecSuccess, let data = found as? Data {
      invoke.resolve(["value": String(data: data, encoding: .utf8) ?? ""])
    } else {
      invoke.reject("could not read the secret (\(status))")
    }
  }

  @objc public func secretDelete(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(SecretArgs.self)
    SecItemDelete(query(args) as CFDictionary)
    invoke.resolve()
  }
}

@_cdecl("init_plugin_levain_device")
func initPlugin() -> Plugin {
  return DevicePlugin()
}
