import Flutter
import UIKit
import UniformTypeIdentifiers
import workmanager_apple

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private var isScreenPrivate = false
  private var isPreviewHidden = false
  private var cover: UIView?

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    excludeDataFromBackup()
    registerBackgroundSync()
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(hideContent), name: UIScene.willDeactivateNotification, object: nil)
    center.addObserver(self, selector: #selector(showContent), name: UIScene.didActivateNotification, object: nil)
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  /// iOS accepts this only before launching has finished. The identifier is also in Info.plist and in Dart.
  private func registerBackgroundSync() {
    WorkmanagerPlugin.setPluginRegistrantCallback { registry in
      GeneratedPluginRegistrant.register(with: registry)
    }
    WorkmanagerPlugin.registerPeriodicTask(
      withIdentifier: "id.gardainflasi.lapangan.sync", earliestBeginInSeconds: NSNumber(value: 15 * 60))
  }

  /// The database, photos and settings stay on this phone: never in iCloud or a computer backup.
  private func excludeDataFromBackup() {
    let manager = FileManager.default
    guard var folder = manager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first else { return }
    try? manager.createDirectory(at: folder, withIntermediateDirectories: true)
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try? folder.setResourceValues(values)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    guard let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "DevicePrivacy") else { return }
    let channel = FlutterMethodChannel(name: "garda/device_privacy", binaryMessenger: registrar.messenger())
    channel.setMethodCallHandler { [weak self] call, result in
      switch call.method {
      case "setScreenPrivate":
        self?.isScreenPrivate = call.arguments as? Bool ?? false
        result(nil)
      case "setPreviewHidden":
        self?.isPreviewHidden = call.arguments as? Bool ?? false
        result(nil)
      case "openSecuritySettings":
        if let settings = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(settings) }
        result(nil)
      case "copySensitive":
        self?.copySensitive(call.arguments as? String ?? "")
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }

  /// The app switcher keeps a picture of the last screen, so a private one is covered first.
  @objc private func hideContent(_ notification: Notification) {
    guard isScreenPrivate || isPreviewHidden, cover == nil,
      let window = (notification.object as? UIWindowScene)?.windows.first
    else { return }
    let cover = UIView(frame: window.bounds)
    cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    cover.backgroundColor = .systemBackground
    window.addSubview(cover)
    self.cover = cover
  }

  @objc private func showContent() {
    cover?.removeFromSuperview()
    cover = nil
  }

  /// Not shared with other devices of the owner, and gone after a minute.
  private func copySensitive(_ text: String) {
    UIPasteboard.general.setItems(
      [[UTType.utf8PlainText.identifier: text]],
      options: [.localOnly: true, .expirationDate: Date(timeIntervalSinceNow: 60)])
  }
}
