# Recipe: read device and network details

On **iOS, Android, macOS and the web**, add `@exact/device` to `packages`
in `app.json`. No operation needs a grant. On Android, the package needs
`permissions["android.permission.ACCESS_NETWORK_STATE"]`.

- `getInfo()` returns `DeviceInfo` with `os`, an architecture name and a
  logical CPU count. On the web, `os` is `"web"`.
- `getNetwork()` returns `NetworkState` once. Allow for `"unknown"` as the
  connection type and a missing `isInternetReachable` value.
- `networkChanges()` is a resource that holds the current `NetworkState` and
  follows its changes. `revision` grows with each change, so a reconnect
  shows even when every other field reads the same.

```contract
use networkChanges, NetworkState from "@exact/device"
component App:
  resource link = networkChanges() as shape NetworkState
  view:
    text link.connection
```

```json app.json
{
  "app": { "id": "com.example.network", "name": "Network" },
  "packages": ["@exact/device"],
  "permissions": {
    "android.permission.ACCESS_NETWORK_STATE": "Shows whether you are online."
  }
}
```

A path to the network says nothing about your server. See how to
[send again after a reconnect](../../../../modules/PACKAGES.md#send-again-after-a-reconnect)
and how to [call an operation](../../../../modules/PACKAGES.md#call-an-operation).
The package has no `getBattery`, `connection` or `powerState` operation.

**Linux and Windows** refuse the package. For the platform alone, all five
targets support the built-in
[`exactPage()`](../../../../modules/BUILTINS.md#read-the-time-the-screen-and-the-page).
