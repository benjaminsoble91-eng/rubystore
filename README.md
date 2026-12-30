# RubyStore / Ra1nstore

An on-device sideloader for iPhone and iPad, iOS 15 and later. Sign with an Apple ID (apps last 7 days and get renewed) or with a .p12 certificate and its profile. One engine, two looks: switch in Settings > Look and feel > Store.

**Download:** [RubyStore.ipa](RubyStore.ipa). Sign it with any sideloader; after that it updates itself from this repo.

## Pairing
Only Apple ID installs need it. On iOS 27: tap Pair, then Settings > Privacy & Security > Developer Mode > Pair with RubyStore (or Ra1nstore), and type the code. A pairing file made on a Mac works too.

## What is where
`core/` engine (Rust), `csign/` signer (C), `ios/` app shell (Objective-C), `ui/` screens, `test/` and `fake/` the tests and the pretend server they run against. `ios/build.sh <version> <build>` makes the IPA.

To release: build, replace `RubyStore.ipa`, and put the new version and SHA-256 in `update.json`.

## Built with
idevice by Jackson Coxson (MIT), Mbed TLS (Apache 2.0), libplist (LGPL 2.1), miniz (MIT), Jost by Owen Earl (OFL).
