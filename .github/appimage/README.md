# Alfred AppImage build inputs (Linux x86_64 only)

These two upstream releases use the moving tag `continuous`. Keep the exact binaries here, not a live download in a build. The hashes in `tools.sh` were checked against the GitHub release asset digests. When refreshing a copy, review the new upstream build and change its hash in the same commit.

- `linuxdeploy-plugin-appimage.AppImage`: [linuxdeploy/linuxdeploy-plugin-appimage](https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/continuous/linuxdeploy-plugin-appimage-x86_64.AppImage), asset 817812036. Build tool only.
- `runtime-x86_64`: [AppImage/type2-runtime](https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64), asset 657374641. Bundled in the resulting AppImage.

See the adjacent upstream license files. Do not run the build tools on a signing runner.
