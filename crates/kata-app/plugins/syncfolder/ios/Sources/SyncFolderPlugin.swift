// SPDX-License-Identifier: AGPL-3.0-or-later
// Kata on the iPhone: the person picks the sync folder in Files, and Kata
// keeps access to it through a security-scoped bookmark. Swift only picks
// and holds access; Rust reads and writes the folder by its path, as on
// the Mac. No iCloud entitlement is used: access comes from the picker.

import Foundation
import SwiftRs
import Tauri
import UIKit
import UniformTypeIdentifiers
import WebKit

struct ResolveArgs: Decodable {
  let bookmark: [UInt8]
}

struct Picked: Encodable {
  let bookmark: [UInt8]
  let path: String
}

struct Resolved: Encodable {
  let path: String
  /// A new bookmark when the kept one had gone stale.
  let fresh: [UInt8]?
}

struct Cancelled: Encodable {
  let cancelled = true
}

class SyncFolderPlugin: Plugin, UIDocumentPickerDelegate {
  private var pending: Invoke?
  /// Folders being accessed; access lasts while Kata runs.
  private var held: [URL] = []

  @objc public func pick(_ invoke: Invoke) {
    DispatchQueue.main.async {
      guard let presenter = invoke.presentingViewController() else {
        invoke.reject("Kata couldn't show the folder picker.")
        return
      }
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: [UTType.folder])
      picker.delegate = self
      picker.allowsMultipleSelection = false
      self.pending = invoke
      presenter.present(picker, animated: true)
    }
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    guard let invoke = pending, let url = urls.first else { return }
    pending = nil
    let started = url.startAccessingSecurityScopedResource()
    do {
      let data = try url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil)
      if started { held.append(url) }
      invoke.resolve(Picked(bookmark: [UInt8](data), path: url.path))
    } catch {
      if started { url.stopAccessingSecurityScopedResource() }
      invoke.reject("Kata couldn't keep access to that folder: \(error.localizedDescription)")
    }
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    pending?.resolve(Cancelled())
    pending = nil
  }

  @objc public func resolve(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(ResolveArgs.self)
    var stale = false
    do {
      let url = try URL(
        resolvingBookmarkData: Data(args.bookmark), options: [], relativeTo: nil,
        bookmarkDataIsStale: &stale)
      if url.startAccessingSecurityScopedResource() { held.append(url) }
      var fresh: [UInt8]? = nil
      if stale, let data = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
        fresh = [UInt8](data)
      }
      invoke.resolve(Resolved(path: url.path, fresh: fresh))
    } catch {
      invoke.reject("Kata couldn't reach the sync folder: \(error.localizedDescription)")
    }
  }
}

@_cdecl("init_plugin_syncfolder")
func initPlugin() -> Plugin {
  return SyncFolderPlugin()
}
