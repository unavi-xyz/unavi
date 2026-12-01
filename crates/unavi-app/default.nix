{ inputs, ... }: {
  perSystem =
    {
      pkgs,
      lib,
      system,
      ...
    }:
    let
      pname = "unavi-app";

      wasmBindgenVersion =
        (fromTOML (builtins.readFile ../../Cargo.lock)).package
        |> lib.findFirst (p: p.name == "wasm-bindgen") (throw "Cargo.lock has no wasm-bindgen")
        |> (p: p.version);

      wasmBindgenAttr = "wasm-bindgen-cli_${builtins.replaceStrings [ "." ] [ "_" ] wasmBindgenVersion}";

      # nixpkgs carries one CLI per wasm-bindgen version it packages, and
      # Cargo.lock moves ahead of it; build the missing version from the crate.
      wasm-bindgen-cli =
        pkgs.${wasmBindgenAttr} or (pkgs.callPackage (
          {
            buildWasmBindgenCli,
            fetchCrate,
            rustPlatform,
          }:
          buildWasmBindgenCli rec {
            src = fetchCrate {
              pname = "wasm-bindgen-cli";
              version = wasmBindgenVersion;
              hash = "sha256-9Og1O/6/VC3sc5hBjoIWBErmLW2UHGMsTQO+6+m/dng=";
            };

            cargoDeps = rustPlatform.fetchCargoVendor {
              inherit src;
              inherit (src) pname version;
              hash = "sha256-j81sUf1m5yXU4FJfGj7GV+hdqVCV8mRmNb0QIsMCjqw=";
            };
          }
        ) { });

      src = lib.fileset.toSource rec {
        root = ../..;
        fileset = lib.fileset.unions [
          (pkgs.crane.fileset.commonCargoSources root)
          (lib.fileset.fileFilter (
            file:
            lib.any file.hasExt [
              "ron"
              "wgsl"
              "wit"
            ]
          ) root)
          ../../LICENSE
          ../../.justfile
          ../../Trunk.toml
          ../../assets
          ../../nu
          ../../hsd
          ../unavi-script/package.json
          ../unavi-script/package-lock.json
          ../unavi-script/runtime.ts
          ../unavi-script/transpile-options.ts
          ../unavi-script/transpile-worker.ts
          ./assets
          ./index.html
          ./initializer.mjs
          ./loader.html
          ./public
          ./secretspec.toml
        ];
      };

      npmSrc = lib.fileset.toSource {
        root = ../unavi-script;
        fileset = lib.fileset.unions [
          ../unavi-script/package.json
          ../unavi-script/package-lock.json
        ];
      };

      npmDeps = pkgs.importNpmLock { npmRoot = npmSrc; };

      cargoArgs = rec {
        inherit pname;
        inherit src;

        doCheck = false;

        # The HSD guests are a separate workspace with their own lock; vendor
        # both so the in-sandbox guest build resolves offline.
        cargoVendorDir = pkgs.crane.vendorMultipleCargoDeps {
          cargoLockList = [
            ../../Cargo.lock
            ../../hsd/Cargo.lock
          ];
        };

        # Shipped Nix packages (native, AppImage, and the web trunk build
        # below) must not carry devtools (egui inspector, bevy/debug): that
        # feature set is default-on in Cargo.toml for local dev builds only.
        cargoExtraArgs = "-p ${pname} --no-default-features";
        strictDeps = true;

        nativeBuildInputs =
          pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux (
            with pkgs;
            [
              binaryen
              clang
              esbuild
              lld
              pkg-config
              wac-cli
              wasm-tools
            ]
          )
          ++ [ inputs.wit-deps.packages.${system}.wit-deps ];

        linkedInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux (
          with pkgs;
          [
            alsa-lib
            libxkbcommon
            openxr-loader
            udev
            vulkan-loader
            wayland
            libX11
            libXcursor
            libXi
            libXrandr
          ]
        );

        buildInputs = linkedInputs;
      };

      wasmCC = {
        CC_wasm32_unknown_unknown = "${pkgs.llvmPackages_21.clang-unwrapped}/bin/clang";
        AR_wasm32_unknown_unknown = "${pkgs.llvmPackages_21.llvm}/bin/llvm-ar";
        CFLAGS_wasm32_unknown_unknown = "--target=wasm32 -O3 -isystem ${pkgs.llvmPackages_21.libclang.lib}/lib/clang/21/include";
      };

      version = (fromTOML (builtins.readFile ../../Cargo.toml)).workspace.package.version;

      desktopItem = pkgs.makeDesktopItem {
        name = pname;
        desktopName = "UNAVI";
        comment = "Peer-to-peer 3D social platform for VR and desktop";
        exec = pname;
        icon = pname;
        categories = [ "Network" ];

        # Matches the primary window's `name`, which is the app_id a compositor
        # has to tie the running window back to this entry.
        startupWMClass = "unavi";

        # Names the entry an integration tool installs, so two versions
        # installed side by side stay distinguishable.
        extraConfig."X-AppImage-Version" = version;
      };

      iconSizes = [
        256
        128
        64
      ];

      cargoArtifacts = pkgs.crane.buildDepsOnly cargoArgs;
      cargoArtifactsWeb = pkgs.crane.buildDepsOnly (
        cargoArgs
        // wasmCC
        // {
          pname = "${pname}-web";
          CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
        }
      );

      nativeArgs = cargoArgs // {
        inherit cargoArtifacts;

        npmRoot = "crates/unavi-script";
        inherit npmDeps;

        nativeBuildInputs = cargoArgs.nativeBuildInputs ++ [
          pkgs.imagemagick
          pkgs.makeWrapper
          pkgs.nodejs
          pkgs.importNpmLock.npmConfigHook
          pkgs.nushell
          pkgs.patchelf
        ];

        preBuild = ''
          nu nu/update-wit-deps.nu --locked
          nu nu/build-hsd.nu --no-examples
        '';

        postInstall = ''
          mkdir -p $out/bin/assets
          cp -r crates/${pname}/assets/* $out/bin/assets/
          cp LICENSE $out
          patchelf --set-rpath "${lib.makeLibraryPath cargoArgs.linkedInputs}" $out/bin/${pname}
          wrapProgram $out/bin/${pname} \
            --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath cargoArgs.linkedInputs}"

          install -Dm444 -t $out/share/applications \
            ${desktopItem}/share/applications/${pname}.desktop

          ${lib.concatMapStringsSep "\n" (size: ''
            install -dm755 $out/share/icons/hicolor/${toString size}x${toString size}/apps
            magick assets/icon-nobg.png -resize ${toString size}x${toString size} \
              $out/share/icons/hicolor/${toString size}x${toString size}/apps/${pname}.png
          '') iconSizes}
        '';
      };

      webArgs =
        cargoArgs
        // wasmCC
        // {
          cargoArtifacts = cargoArtifactsWeb;

          npmRoot = "crates/unavi-script";
          inherit npmDeps;

          nativeBuildInputs = cargoArgs.nativeBuildInputs ++ [
            pkgs.brotli
            pkgs.just
            pkgs.nodejs
            pkgs.importNpmLock.npmConfigHook
            pkgs.nushell
          ];
          inherit wasm-bindgen-cli;

          preBuild = ''
            nu nu/update-wit-deps.nu --locked
            nu nu/build-hsd.nu --no-examples
          '';

          buildPhaseCargoCommand = ''
            just web --release
            just web-compress
          '';

          installPhaseCommand = ''
            cp -r dist $out
          '';

          postInstall = ''
            cp LICENSE $out
          '';
        };

      packageDrv = pkgs.crane.buildPackage nativeArgs;
    in
    {
      packages = {
        "${pname}" = packageDrv;
        "${pname}-web" = pkgs.crane.buildTrunkPackage (webArgs // { pname = "${pname}-web"; });
      }
      // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
        "${pname}-appimage" = inputs.nix-appimage.lib.${system}.mkAppImage {
          program = "${packageDrv}/bin/${pname}";

          squashfsArgs = [
            "-b"
            "1M"
            "-comp"
            "xz"
            "-Xbcj"
            "x86"
            "-Xdict-size"
            "100%"
          ];
        };
      };
    };
}
