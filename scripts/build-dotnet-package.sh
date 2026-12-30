#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"

if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]] || ! getconf GNU_LIBC_VERSION >/dev/null 2>&1; then
    echo "The bridge package must be built and tested on Linux x64 with glibc." >&2
    exit 1
fi

metadata="$(cargo metadata --locked --no-deps --format-version 1)"
version="$(python3 -c '
import json, sys
versions = {package["name"]: package["version"] for package in json.load(sys.stdin)["packages"]}
if versions["ermya-graph-ffi"] != versions["ermya-graph"]:
    raise SystemExit("Engine and bridge Cargo versions must match.")
print(versions["ermya-graph"])
' <<< "${metadata}")"
cargo_target="$(python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])' <<< "${metadata}")"
if [[ $# -gt 1 || "${1-${version}}" != "${version}" ]]; then
    echo "The release version must match the Cargo workspace version (${version})." >&2
    exit 1
fi

artifacts="${cargo_target}/dotnet"
package_dir="${artifacts}/package/release"
consumer="${repo_root}/dotnet/Ermya.Graph.InteropTests/Ermya.Graph.InteropTests.csproj"
native_target=x86_64-unknown-linux-gnu
native_library="${cargo_target}/${native_target}/release/libermya_graph_ffi.so"

cargo build --locked --release --target "${native_target}" -p ermya-graph-ffi
dotnet pack dotnet/Ermya.Graph --configuration Release --artifacts-path "${artifacts}" --output "${package_dir}" \
    -p:ErmyaPackageVersion="${version}" -p:ContinuousIntegrationBuild=true \
    -p:ErmyaNativeLibrary="${native_library}"

package="${package_dir}/Ermya.Graph.${version}.nupkg"
# Isolate restore, build and publish outputs by package content, even when
# multiple local builds share the same package version.
package_hash="$(sha256sum "${package}" | cut -d ' ' -f 1)"
consumer_artifacts="${artifacts}/package-tests/${package_hash}"
publish_dir="${consumer_artifacts}/publish"
consumer_options=(-p:ErmyaPackageVersion="${version}" -p:RestorePackagesPath="${consumer_artifacts}/packages" -p:UseAppHost=false)
dotnet restore "${consumer}" --source "${package_dir}" --artifacts-path "${consumer_artifacts}" "${consumer_options[@]}"
dotnet publish "${consumer}" --no-restore --no-self-contained --configuration Release \
    --artifacts-path "${consumer_artifacts}" --output "${publish_dir}" "${consumer_options[@]}"
cmp "${native_library}" "${publish_dir}/runtimes/linux-x64/native/libermya_graph_ffi.so"

cargo +nightly rustdoc --locked -p ermya-graph --lib -- -Z unstable-options --output-format json
python3 scripts/check_dotnet_api_inventory.py --require-verified "${cargo_target}/doc/ermya_graph.json" docs/dotnet-api-inventory.tsv
cargo +nightly rustdoc --locked -p ermya-graph --lib --all-features -- -Z unstable-options --output-format json --document-hidden-items
python3 scripts/check_dotnet_api_inventory.py --all-features --require-verified "${cargo_target}/doc/ermya_graph.json" docs/dotnet-api-inventory.tsv

(
    cd "${publish_dir}"
    env -u LD_LIBRARY_PATH dotnet Ermya.Graph.InteropTests.dll
    env -u LD_LIBRARY_PATH dotnet Ermya.Graph.InteropTests.dll --verify-inventory "${repo_root}/docs/dotnet-api-inventory.tsv"
)
printf 'Verified package: %s\n' "${package}"
