"""Build a native WidgetKit extension and sign the nested bundle inside out."""
from pathlib import Path
import os
import plistlib
import re
import subprocess
import tempfile

SOURCE = Path(__file__).resolve().parents[1] / 'macos' / 'WidgetKit'


def signing_identity():
    wanted = os.environ.get('EG_SIGN_IDENTITY', 'Apple Development')
    identities = subprocess.check_output(['security', 'find-identity', '-v', '-p', 'codesigning'], text=True)
    matches = [(key, team) for key, name, team in re.findall(
        r'([A-Fa-f0-9]{40}) "([^"]+? \(([A-Z0-9]{10})\))"', identities)
        if wanted in (key, name, name.split(':')[0])]
    if len(matches) != 1:
        raise SystemExit('Set EG_SIGN_IDENTITY to a single valid Apple signing identity.')
    return matches[0]


def build(bundle, target, version):
    key, team = signing_identity()
    group = f'{team}.ch.peaks.easy-glucose.widget'
    arch = target.split('-')[0] or os.uname().machine
    arch = 'arm64' if arch == 'aarch64' else arch
    host = bundle / 'Contents'
    libs = subprocess.check_output(['otool', '-L', host / 'MacOS/easy-glucose'], text=True)
    if 'WidgetKit.framework' not in libs:
        raise SystemExit('Rebuild the host with cargo build --release --features widgetkit.')
    plist = host / 'Info.plist'
    info = plistlib.loads(plist.read_bytes())
    info['EasyGlucoseGroup'] = group
    plist.write_bytes(plistlib.dumps(info))
    extension = host / 'PlugIns' / 'ReadingWidget.appex'
    contents = extension / 'Contents'
    executable = contents / 'MacOS' / 'ReadingWidget'
    executable.parent.mkdir(parents=True, exist_ok=True)
    (contents / 'Info.plist').write_bytes(plistlib.dumps({
        'CFBundleName': 'ReadingWidget',
        'CFBundleDisplayName': 'Easy Glucose',
        'CFBundleIdentifier': info['CFBundleIdentifier'] + '.reading',
        'CFBundleExecutable': executable.name,
        'CFBundleVersion': version,
        'CFBundleShortVersionString': version,
        'CFBundlePackageType': 'XPC!',
        'CFBundleDevelopmentRegion': 'en',
        'LSMinimumSystemVersion': '12.0',
        'EasyGlucoseGroup': group,
        'NSExtension': {'NSExtensionPointIdentifier': 'com.apple.widgetkit-extension'},
    }))
    for language in ('en', 'fr'):
        resources = contents / 'Resources' / f'{language}.lproj'
        resources.mkdir(parents=True, exist_ok=True)
        (resources / 'Localizable.strings').write_bytes((SOURCE / f'{language}.strings').read_bytes())
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(['xcrun', 'swiftc', '-parse-as-library', '-O', '-application-extension',
                        '-target', f'{arch}-apple-macosx12.0', '-module-cache-path', folder,
                        SOURCE / 'Shared.swift', SOURCE / 'ReadingWidget.swift', '-o', executable],
                       check=True)
        for app in (extension, bundle):
            rights = {'com.apple.security.application-groups': [group]}
            if app == extension:
                rights['com.apple.security.app-sandbox'] = True
            entitlements = Path(folder) / 'rights.plist'
            entitlements.write_bytes(plistlib.dumps(rights))
            subprocess.run(['codesign', '--force', '--sign', key, '--entitlements', entitlements,
                            '--generate-entitlement-der', app], check=True)
    subprocess.run(['codesign', '--verify', '--deep', '--strict', bundle], check=True)
