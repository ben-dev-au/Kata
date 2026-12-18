// SPDX-License-Identifier: AGPL-3.0-or-later
// Kata on the iPhone: the person picks the sync folder in Files, and Kata
// keeps access to it through a security-scoped bookmark. Swift only picks
// and holds access; Rust reads and writes the folder by its path, as on
// the Mac. No iCloud entitlement is used: access comes from the picker.
// Export uses Files too: Rust writes the export, and Save to Files puts a
// copy where the person chooses.

import Foundation
import SwiftRs
import Tauri
import UIKit
import UniformTypeIdentifiers
import WebKit

struct ResolveArgs: Decodable {
  let bookmark: [UInt8]
}

struct ExportArgs: Decodable {
  let path: String
}

struct Saved: Encodable {
  let name: String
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

/// The picker showing, and the call waiting on it.
private enum Showing {
  case folder(Invoke)
  case export(Invoke)
}

class SyncFolderPlugin: Plugin, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate {
  /// One picker at a time: a second call while one shows is refused, so
  /// no call is left waiting on an answer that never comes.
  private var showing: Showing?
  /// Folders being accessed; access lasts while Kata runs.
  private var held: [URL] = []

  @objc public func pick(_ invoke: Invoke) {
    DispatchQueue.main.async {
      guard self.showing == nil else {
        invoke.reject("Files is already open in Kata.")
        return
      }
      // Something already showing (an alert, a sheet) would leave the
      // picker unshown and the call waiting.
      guard let presenter = invoke.presentingViewController(), presenter.presentedViewController == nil else {
        invoke.reject("Kata couldn't show the folder picker.")
        return
      }
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: [UTType.folder])
      picker.delegate = self
      picker.allowsMultipleSelection = false
      picker.presentationController?.delegate = self
      self.showing = .folder(invoke)
      presenter.present(picker, animated: true)
    }
  }

  /// Save to Files for a copy of the file at `path`, which Kata removes
  /// once this answers.
  @objc public func export(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(ExportArgs.self)
    DispatchQueue.main.async {
      guard self.showing == nil else {
        invoke.reject("Files is already open in Kata.")
        return
      }
      guard let presenter = invoke.presentingViewController(), presenter.presentedViewController == nil else {
        invoke.reject("Kata couldn't show Save to Files.")
        return
      }
      let picker = UIDocumentPickerViewController(
        forExporting: [URL(fileURLWithPath: args.path)], asCopy: true)
      picker.delegate = self
      picker.presentationController?.delegate = self
      self.showing = .export(invoke)
      presenter.present(picker, animated: true)
    }
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    guard let waiting = showing else { return }
    showing = nil
    switch waiting {
    case .export(let invoke):
      // The name it was saved under: Files may have changed it to avoid
      // replacing a file already there.
      if let url = urls.first {
        invoke.resolve(Saved(name: url.lastPathComponent))
      } else {
        invoke.resolve(Cancelled())
      }
    case .folder(let invoke):
      guard let url = urls.first else {
        invoke.resolve(Cancelled())
        return
      }
      keep(url, for: invoke)
    }
  }

  /// Holds access to the picked folder and answers with its bookmark.
  private func keep(_ url: URL, for invoke: Invoke) {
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
    answerCancelled()
  }

  /// A picker swiped away may close without saying it was cancelled.
  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    answerCancelled()
  }

  /// Answers the waiting call as cancelled, if one still waits.
  private func answerCancelled() {
    switch showing {
    case .folder(let invoke), .export(let invoke):
      invoke.resolve(Cancelled())
    case nil:
      break
    }
    showing = nil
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
