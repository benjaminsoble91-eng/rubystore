"""RubyStore's Info.plist. usage: plist.py <out> <version> <build>"""
import plistlib, sys
out, ver, build = sys.argv[1:4]
T = lambda i, d, ext, conf=('public.data',), mime=None: {'UTTypeIdentifier': i, 'UTTypeDescription': d, 'UTTypeConformsTo': list(conf), 'UTTypeTagSpecification': {'public.filename-extension': ext, **({'public.mime-type': mime} if mime else {})}}
D = lambda n, types: {'CFBundleTypeName': n, 'LSHandlerRank': 'Alternate', 'CFBundleTypeRole': 'Viewer', 'LSItemContentTypes': types}
alt = {k: {'CFBundleIconFiles': [f'Icon-{k}60x60'], 'UIPrerenderedIcon': False} for k in ('emerald', 'night', 'paper', 'rain', 'rainnight', 'ripple', 'pane')}; pad = lambda k: [f'Icon-{k}60x60', f'Icon-{k}76x76', f'Icon-{k}83.5x83.5']
plistlib.dump({
    'CFBundleDevelopmentRegion': 'en', 'CFBundleInfoDictionaryVersion': '6.0', 'CFBundleIdentifier': 'com.mymculture.rubystore', 'CFBundleName': 'RubyStore', 'CFBundleDisplayName': 'RubyStore', 'CFBundleExecutable': 'RubyStore', 'CFBundlePackageType': 'APPL', 'CFBundleShortVersionString': ver, 'CFBundleVersion': build,
    'MinimumOSVersion': '15.0', 'UIDeviceFamily': [1, 2], 'LSRequiresIPhoneOS': True, 'UIRequiredDeviceCapabilities': ['arm64'], 'CFBundleSupportedPlatforms': ['iPhoneOS'], 'DTPlatformName': 'iphoneos', 'DTPlatformVersion': '16.5', 'DTSDKName': 'iphoneos16.5',
    'CFBundleIcons': {'CFBundlePrimaryIcon': {'CFBundleIconFiles': ['Icon-round60x60'], 'UIPrerenderedIcon': False}, 'CFBundleAlternateIcons': alt},
    'CFBundleIcons~ipad': {'CFBundlePrimaryIcon': {'CFBundleIconFiles': pad('round'), 'UIPrerenderedIcon': False}, 'CFBundleAlternateIcons': {k: {'CFBundleIconFiles': pad(k), 'UIPrerenderedIcon': False} for k in alt}},
    'UIApplicationSceneManifest': {'UIApplicationSupportsMultipleScenes': False, 'UISceneConfigurations': {'UIWindowSceneSessionRoleApplication': [{'UISceneConfigurationName': 'Default', 'UISceneDelegateClassName': 'RSScene'}]}},
    'UILaunchScreen': {}, 'UISupportedInterfaceOrientations': ['UIInterfaceOrientationPortrait'], 'UISupportedInterfaceOrientations~ipad': ['UIInterfaceOrientationPortrait', 'UIInterfaceOrientationPortraitUpsideDown', 'UIInterfaceOrientationLandscapeLeft', 'UIInterfaceOrientationLandscapeRight'], 'UIViewControllerBasedStatusBarAppearance': True, 'CADisableMinimumFrameDurationOnPhone': True,
    'UIBackgroundModes': ['audio', 'fetch', 'processing'], 'BGTaskSchedulerPermittedIdentifiers': ['com.mymculture.rubystore.refresh', 'com.mymculture.rubystore.renew'],
    'NSLocalNetworkUsageDescription': 'RubyStore talks to this iPhone itself over the local network, to pair with it and install your apps.', 'NSBonjourServices': ['_remotepairing-pairable-host._tcp', '_remotepairing._tcp', '_rubystore._tcp'],
    'NSAppTransportSecurity': {'NSAllowsArbitraryLoads': True, 'NSAllowsLocalNetworking': True}, 'LSApplicationQueriesSchemes': ['localdevvpn', 'shadowrocket', 'stosvpn'], 'ITSAppUsesNonExemptEncryption': False,
    'CFBundleURLTypes': [{'CFBundleURLName': 'com.mymculture.rubystore', 'CFBundleTypeRole': 'Editor', 'CFBundleURLSchemes': ['rubystore']}], 'LSSupportsOpeningDocumentsInPlace': False,
    'CFBundleDocumentTypes': [D('App', ['com.apple.itunes.ipa', 'com.opa334.trollstore.tipa', 'public.zip-archive']), D('Certificate', ['com.rsa.pkcs-12', 'com.apple.mobileprovision']), D('Pairing file', ['com.mymculture.rubystore.pairing', 'com.mymculture.rubystore.pairing2'])],
    'UTImportedTypeDeclarations': [T('com.apple.itunes.ipa', 'iOS App', ['ipa']), T('com.opa334.trollstore.tipa', 'iOS App', ['tipa']), T('com.apple.mobileprovision', 'Provisioning Profile', ['mobileprovision', 'provisionprofile']), T('com.mymculture.rubystore.pairing', 'Pairing File', ['mobiledevicepairing']), T('com.mymculture.rubystore.pairing2', 'Pairing File', ['mobiledevicepair'])],
}, open(out, 'wb'))
