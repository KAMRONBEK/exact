# Sentry checkout example

Run a checkout against a local receiver on web, Android, iOS or macOS.
You can try the entire checkout without a Sentry account.

## Start the receiver

[Start Sentry Local and build the example](GUIDE.md#start-the-receiver).
Press **Send test error** and match the ID on screen to the receiver's
`CheckoutError`. Send feedback, then an anonymous message. The feedback
should reference the same error and the message should have no customer ID.

## Use the pattern in an app

[Install the reporter](GUIDE.md#use-the-pattern-in-an-app) and choose when
your app can report. The [diagnostics guide](DIAGNOSTICS.md) covers tracing,
profiling and replay.

## Check and upload in CI

[Check release symbols](GUIDE.md#check-and-upload-in-ci) against the
artifacts from the same build before enabling any upload.
