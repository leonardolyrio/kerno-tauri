# Maintainer: Leonardo Lyrio <https://github.com/leonardolyrio/kerno-tauri>
pkgname=kerno
pkgver=0.1.0
pkgrel=1
pkgdesc="Diagnóstico visual de hardware, saúde de discos (SMART), limpeza segura, serviços e logs do sistema"
arch=('x86_64')
url="https://github.com/leonardolyrio/kerno-tauri"
license=('MIT')
depends=('webkit2gtk-4.1' 'gtk3' 'libayatana-appindicator' 'openssl')
makedepends=('rust' 'cargo' 'nodejs' 'npm' 'librsvg')
optdepends=(
  'smartmontools: leitura detalhada de atributos SMART e temperatura dos discos'
  'polkit: elevação gráfica (pkexec) para controlar serviços e otimizações'
)
source=("${pkgname}-${pkgver}.tar.gz::${url}/archive/refs/tags/v${pkgver}.tar.gz")
sha256sums=('SKIP')

prepare() {
  cd "${srcdir}/kerno-tauri-${pkgver}" 2>/dev/null || cd "${startdir}"
  npm install
  npx tauri icon logo.svg
}

build() {
  cd "${srcdir}/kerno-tauri-${pkgver}" 2>/dev/null || cd "${startdir}"
  npm run build
  cargo build --release --manifest-path src-tauri/Cargo.toml
}

package() {
  cd "${srcdir}/kerno-tauri-${pkgver}" 2>/dev/null || cd "${startdir}"

  install -Dm755 "src-tauri/target/release/kerno" "${pkgdir}/usr/bin/kerno"
  install -Dm644 "logo.svg" "${pkgdir}/usr/share/icons/hicolor/scalable/apps/kerno.svg"
  install -Dm644 "LICENSE" "${pkgdir}/usr/share/licenses/${pkgname}/LICENSE"

  install -dm755 "${pkgdir}/usr/share/applications"
  cat << 'EOF' > "${pkgdir}/usr/share/applications/kerno.desktop"
[Desktop Entry]
Name=Kerno
Comment=Diagnóstico de hardware, discos SMART, limpeza e logs do sistema
Exec=kerno
Icon=kerno
Terminal=false
Type=Application
Categories=System;Utility;
Keywords=hardware;smart;disk;system;monitor;
EOF
}
