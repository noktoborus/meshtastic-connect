{
  description = "Meshtastic Connect development shell";

  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-unstable/nixexprs.tar.xz";

  outputs = { nixpkgs, ... }: {
    devShells = nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system:
      let pkgs = nixpkgs.legacyPackages.${system};
      in {
        default = pkgs.mkShell {
          packages = with pkgs; [
            bash git ripgrep cargo rustc clippy rustfmt trunk wasm-bindgen-cli
            pkg-config protobuf cmake perl lld sccache
            udev wayland libxkbcommon libGL vulkan-loader libx11 libxcursor libxi libxrandr
          ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [
            wayland libxkbcommon libGL vulkan-loader libx11 libxcursor libxi libxrandr
          ]);
        };
      });
  };
}
