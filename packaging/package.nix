{
  lib,
  rustPlatform,
  cmake,
  pkg-config,
  aws-lc,
}:
rustPlatform.buildRustPackage {
  pname = "wam";
  version = "0.2.1";

  src = lib.cleanSource ../.;

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    cmake
    pkg-config
  ];

  buildInputs = [
    aws-lc
  ];

  meta = {
    description = "A simple CLI/TUI web-app manager";
    homepage = "https://github.com/bardiya01/wam";
    license = lib.licenses.mit;
    mainProgram = "wam";
    platforms = lib.platforms.unix;
  };
}
