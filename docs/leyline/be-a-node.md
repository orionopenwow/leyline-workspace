# Be a node

Your PC can help the Leyline network while you're not playing. No game running, no extra programs, no ports to open.

<!-- TODO(owner): this opening in your words -->

<!-- if not be_a_node -->
> **Not open yet.** Be a node is built, but it isn't switched on for players yet. The card on the Host page says **Not open yet** and its switch stays off until the Leyline team opens it for everyone at once. This page says how it will work.

<!-- end if -->
## Why this matters now

**Status, 27 Nov 2026:** built, switched off. Leyline's own relays closed with our server on 26 Nov 2026.

From here on, the network stands on players. Most friends will connect straight to each other. Those who can't
will go through community relays: PCs run by players who choose to carry others. Those relays pass sealed bytes
they can't read, hold sealed messages for friends who are offline, and pass on the signed lists launchers use to
find realms and releases. The more players run one, the harder the network is to switch off.

Becoming a community relay is how you help keep the network up. Until it opens, the parts below that mention our
relays describe how it worked with our server. See [Joining a world](joining.md) and
[The way forward](way-forward.md).

## The switch

In the launcher: **Host**. The **Be a node** card is at the top. Press the switch: **On**.

While it is on, your PC shares Leyline's own files with other players: the launcher's installers, the Host pack,
the Leyline addons and the source code of the server software. Each file is checked against Leyline's signed list
before it is shared. It never shares game files or a game client, and it never shows your address.

The card says what it is doing and how much it has shared today and in all.

- **Pause** stops it until you press **Resume**.
- **Limits**: upload in KB/s, connections at most, MB per day (then it rests until tomorrow), and **Only while this PC
  is idle and plugged in** (on unless you untick it).
- **Keep running when I close the window**: Leyline stays in the taskbar, minimized. **Quit Leyline** on the card
  closes it for real.
- **Start with Windows**: Leyline opens minimized when you log in to Windows, the node working.

It shows **Not open yet** until it opens for everyone at once. The Leyline team can stop every node at once; yours
then stops within half an hour and starts again by itself when they turn it back on.

## Carry players (a relay for friends who can't connect directly)

**Settings › Network › Be a node › Carry players** makes this PC a relay any launcher can use while Be a node runs,
within this card's caps (players at once, MB a day). See [Run a relay](run-a-relay.md).

## Advanced: carry players

Leyline's relays pass players' game connections to the realms they play on. You can help carry that load from your own PC.

**What it does:** passes other players' game connections through your PC. It never stores or shares game files or game clients.

### Turn it on

On the Be a node card, open **Advanced: full relay**, then **Open Help carry the network** (or Host, then the **Network** tab, then **Help carry the network**).

In the launcher: Host, then the **Network** tab, then **Help carry the network**.

**Can other players reach this PC?** on the same card tells you first whether your router lets players in.

1. Type your PC's public name (like `node.example.org`).
2. Set your caps: upload in KB/s, and the most players at once.
3. Leave **Only while this PC is idle and plugged in** on if you use this PC.
4. Press **Start helping**.

The line above the caps then says how many players your PC carries now. **Turn off** stops it in one click.

It shows **Not open yet** until it opens for everyone at once.

### What it needs

| | |
|---|---|
| A public name | a DNS name that points at your PC |
| Open ports | TCP 80, 443 and 41000 to 41051, reachable from the internet |
| Docker | the Host pack runs the relay in a container |

Hosting a realm needs no open ports. Carrying for others does, because players connect to your PC.

### Caps and pausing

- **Upload, KB/s**: everything your PC sends for others, together.
- **Players at most**: new players are turned away once it is full; they go to another relay.
- **Only while idle and plugged in**: when you use your PC, or it runs on battery, it takes no new players. Players already on it finish their session.

### What other people see

- Players connect to your PC's public name. Your home address is that name's address.
- Your PC sees their game traffic, chat included. It never sees passwords: the game's login does not send them.
- Hosts never see players' addresses, and players never see hosts' addresses.

### How the network stays safe

How it worked with our server (the checks below came from Leyline's relay, which closed). With no centre, a node
will be checked by the launchers that use it, from signed records, instead.

- Your PC signs up with a key it makes itself. The Leyline relay checks every two minutes that it answers with that key.
- Players are sent to a node only after it passed that check, and to the closest one with room. If it does not answer, they use our relays at once.
- The Leyline team can stop one node, or every node at once. A stopped node takes no new players within about a minute.

### Turning it off

Press **Turn off**. Or, in the Host pack folder:

```
docker compose -f docker-compose.volunteer-relay.yml down
```
