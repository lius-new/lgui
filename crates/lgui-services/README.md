# LGUI Services

`lgui-services` owns desktop service contracts for clipboard, dialogs, URL opening,
notifications, and tray integration. Optional system adapters are selected through features.

## Incoming URLs

With the `incoming-url` feature, `ApplicationContext::incoming_urls()` returns the queue of
URLs the system hands to the running application through a registered URL scheme. Install a
handler with `set_handler`; URLs that arrived earlier, including the one that started the
process, are delivered to it first and in order. The service does not parse or filter a URL.

Only macOS delivers into it today (Apple `GURL` events, which the winit backend registers
before the event loop runs). On Windows and Linux the system starts a process with the URL as
an argument, so an application reads its arguments there. The bundle must declare the scheme
(`CFBundleURLTypes`) for macOS to send it.

