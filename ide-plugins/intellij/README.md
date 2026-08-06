# PulseCap IntelliJ Plugin

IntelliJ IDEA 2024.3+ plugin for exporting Spring MVC controllers and Apache Dubbo services as PCAS JSON.

## Build

Use JDK 21:

```shell
./gradlew buildPlugin
```

The plugin archive is generated under `build/distributions/`.

## Export

Configure the pairing token under `Settings | Tools | PulseCap`. In the editor, right-click inside
a Spring Controller and select `导出到 PulseCap` to export that Controller only. In the Project view,
right-click a Java file, directory, or package to recursively export every Controller and Dubbo service below it.
The scanner discovers Dubbo services from `@DubboService` (including legacy Dubbo `@Service`) providers and
exports only their implemented interfaces. Interface names, methods, types, and JavaDoc are never read from the
implementation class. Triple/Protobuf metadata is preserved from the provider annotation.
Each Controller or RPC service becomes its own PulseCap collection; the source type JavaDoc is used as the
collection name and description. The plugin shows one aggregated import diff before applying the selected
changes. When direct delivery fails, it writes one or more `.pcap-api.json` files under the project
root and puts the PCAS documents on the clipboard.

For a local IDEA SDK build (useful on the developer machine):

```shell
./gradlew buildPlugin -PlocalIdeaPath="$HOME/Applications/IntelliJ IDEA.app/Contents"
```
