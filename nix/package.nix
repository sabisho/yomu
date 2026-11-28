# The yomu package. Used by the flake (`nix build`, the overlay) and usable directly:
#
#   pkgs.callPackage ./nix/package.nix { }
#   pkgs.callPackage ./nix/package.nix { enableX11 = true; }
{
  lib,
  rustPlatform,
  pkg-config,
  cmake,
  makeWrapper,
  fontconfig,
  freetype,
  libxkbcommon,
  wayland,
  vulkan-loader,
  libGL,
  libxcb,
  libx11,
  libxcursor,
  libxi,
  libxrandr,
  enableX11 ? false,
}:

let
  # Wayland-first runtime libraries gpui links against or opens via dlopen.
  # X11 libraries are only included when `enableX11 = true`.
  runtimeLibs = [
    wayland
    libxkbcommon
    vulkan-loader
    libGL
    fontconfig
    freetype
  ] ++ lib.optionals enableX11 [
    libxcb
    libx11
    libxcursor
    libxi
    libxrandr
  ];
  cargoToml = lib.importTOML ../Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = "yomu";
  version = cargoToml.package.version;

  # Only the files the build needs, so editing docs does not trigger a rebuild.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../.cargo
      ../LICENSE
      ../themes.example.toml
      ../src
      ../vendor
      ../packaging
      ../assets
      ../resources
      ../build.rs
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;
  buildFeatures = lib.optionals enableX11 [ "x11" ];

  nativeBuildInputs = [
    pkg-config
    cmake
    makeWrapper
  ];
  buildInputs = runtimeLibs;

  # The UI tests need gpui's test platform; run them with `cargo test` in the dev shell.
  doCheck = false;

  postInstall = ''
    install -Dm644 LICENSE $out/share/licenses/yomu/LICENSE
    install -Dm644 packaging/yomu.desktop $out/share/applications/yomu.desktop
    for sz in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do
      if [ -f "assets/icons/$sz.png" ]; then
        install -Dm644 "assets/icons/$sz.png" "$out/share/icons/hicolor/$sz/apps/yomu.png"
      fi
    done
    install -Dm644 assets/logo.png $out/share/pixmaps/yomu.png
  '';

  # Without this, gpui cannot find libwayland / libvulkan at runtime on NixOS.
  postFixup = ''
    wrapProgram $out/bin/yomu --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs}
  '';

  meta = {
    description = "Minimal, GPU-accelerated, Wayland-native manga reader";
    mainProgram = "yomu";
    platforms = lib.platforms.linux;
    license = lib.licenses.mit;
  };
}
