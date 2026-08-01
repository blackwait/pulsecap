# PulseCap IntelliJ Plugin

IntelliJ IDEA 2024.3+ plugin for exporting Spring MVC controllers as PCAS JSON.

## Build

Use JDK 21:

```shell
./gradlew buildPlugin
```

The plugin archive is generated under `build/distributions/`.

## Export

Configure the pairing token under `Settings | Tools | PulseCap`. In the Project view, right-click
a project root, directory, or Java controller file and select `导出 API 到 PulseCap`. The plugin
shows the import diff before sending it to the loopback service. When direct delivery fails, it
writes `.pcap-api.json` to the project root and puts the same PCAS document on the clipboard.
