{ config, lib, pkgs, ... }:

let
  cfg = config.programs.yomu;
in
{
  options.programs.yomu = {
    enable = lib.mkEnableOption "Yomu manga and comic reader";

    enableX11 = lib.mkEnableOption "optional X11 fallback support for Yomu";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ./package.nix { inherit (cfg) enableX11; };
      defaultText = lib.literalExpression "pkgs.callPackage ./package.nix { inherit (cfg) enableX11; }";
      description = "The Yomu package to install.";
    };

    defaultMimeAssociations = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Whether to register Yomu as the default handler for CBZ and CBR comic archives.";
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];

    xdg.mimeApps.defaultApplications = lib.mkIf cfg.defaultMimeAssociations {
      "application/vnd.comicbook+zip" = [ "yomu.desktop" ];
      "application/vnd.comicbook-rar" = [ "yomu.desktop" ];
      "application/x-cbz" = [ "yomu.desktop" ];
      "application/x-cbr" = [ "yomu.desktop" ];
    };
  };
}
