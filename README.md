<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="docs/images/cover-mobile.png">
    <img src="docs/images/cover.png" width="960" alt="ChatSeam — Pick up where you left off. A desktop and a laptop show the same saved Codex conversations.">
  </picture>
</p>

<p align="center">
  <strong>Start a Codex conversation on your desktop and continue it on your laptop.</strong><br>
  ChatSeam syncs saved chats, projects and sidebar organization over your local network.
</p>

<p align="center">
  <a href="#install"><img height="36" src="docs/images/install.svg" alt="Install"></a>
  <a href="#get-started"><img height="36" src="docs/images/start.svg" alt="Get started"></a>
  <a href="docs/guide.md"><img height="36" src="docs/images/docs.svg" alt="Guide"></a>
</p>

## Install

On **each Windows x64 PC**, use a GitHub account with access to this private repository.

1. In Codex, open **Plugins → Add → Add a marketplace**.
2. Paste this into **Source** and select **Add marketplace**.

   ```text
   alvin-cmd/ChatSeam
   ```

3. Open **ChatSeam** in the new marketplace and select **+** to install.

Open **ChatSeam** from the sidebar. If it's hidden, check **More → Customize sidebar**.

[Install from the CLI](docs/guide.md#install-from-the-cli) · [Update](docs/guide.md#update-chatseam) · [Troubleshooting](docs/guide.md#troubleshooting)

## Get started

1. **Enable ChatSeam** on both computers. Review permissions and name each device.
2. Select **Pair computer → Start pairing** on both PCs while they're on the same private network. Select **Codes match** only if all eight digits agree.
3. **Check the laptop.** Open **Conversations** and find your latest saved turn. Once it's there, you can turn off the desktop.
4. **Continue on this PC.** Open the saved chat, select the laptop and choose **Continue in Codex**. Review the project folder and open the prepared conversation.

<p align="center">
  <a href="plugin/assets/devices.png"><picture>
    <source media="(max-width: 500px)" srcset="docs/images/device-selector-dark-mobile.png">
    <img src="plugin/assets/devices.png" width="472" alt="ChatSeam’s device selector with Continue on this PC and Travel laptop.">
  </picture></a>
</p>

The selector is inside ChatSeam. To move work to another computer, finish the active task first. ChatSeam checks the destination folder and flags local changes. Open the prepared chat **on the destination** to run future commands there. [How device switching works](docs/guide.md#change-where-the-next-task-runs)

<details>
  <summary>Watch the desktop-to-laptop handoff</summary>
  <p align="center">
    <img src="docs/images/device-switch.gif" width="480" alt="The desktop selects the laptop, reviews its workspace and prepares a conversation. The laptop opens the saved messages.">
  </p>

  The demo uses the packaged plugin and two disposable Codex profiles on one PC. The screenshots use example data in the same dark panel. [How we tested it](docs/verification.md#interface-captures)
</details>

## What syncs

| | What to expect |
| --- | --- |
| Conversations | Saved user and assistant messages, titles, timestamps, archive state and supported inline images. You can read synced messages offline. New model turns need a connection to your provider. |
| Sidebar | Projects, supported colors and icons, ordering, sections, membership and pins. [Map local folders](docs/guide.md#map-a-project) when paths differ. |
| Project files | **Off by default.** Each computer must opt in per project. Only eligible text files transfer. |
| Conflicts | Review competing versions before choosing one. Both stay in recovery history. Deleting a local chat leaves the other copy intact. |

**Windows x64 alpha.** Native continuation was tested with Codex CLI `0.180.0-alpha.5.1`. It may create a new thread. Other builds can fall back to the saved conversation browser. Running tasks, credentials and hidden instructions never transfer. The unsigned build has been tested with simulated devices on one PC.

[Compatibility](docs/compatibility.md) · [Screenshots and tests](docs/verification.md) · [Privacy](PRIVACY.md) · [Security](SECURITY.md) · [Architecture](docs/architecture.md) · [Contributing](CONTRIBUTING.md) · [Remove ChatSeam](docs/guide.md#remove-chatseam) · [MIT](LICENSE)
