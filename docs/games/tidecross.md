# Tidecross — reference game 5

Two trucks leave an island every turn. The grain mill and the sawmill have ten turns to deliver
eight loads each. On a shared crossing, only one truck can travel. Which load pays for the next bridge?

![Two loaded trucks crossing the harbor](../../examples/tidecross/tests/refs/dual.png)

## Play from source

```bash
cargo run --release -p tidecross -- serve examples/tidecross
cargo run --release -p tidecross -- test examples/tidecross
```

The game command can serve its own CPU module. For the GPU players, run `cargo xtask gpu` first,
then use the following commands from the engine checkout.

```bash
cargo run --release --manifest-path players/Cargo.toml -p tidecross_player --bin tidecross-player -- examples/tidecross
cargo run --release -p tidecross -- serve examples/tidecross --web-player target/web-player-tidecross
```

## How to play

1. Select **Grain first** or **Timber first** to dispatch a wave. The up and down keys do the
   same. A new grain load and a new timber load join their queues. A delivery earns two credits
   for grain or three for timber. You are paid on arrival.
2. Check the old bridge. It lifts for shipping during turns five and nine. If no route is open,
   a dispatch advances the turn and both loads wait.
3. Spend eight credits on **North bridge** or **South bridge** between dispatches. The dotted
   lines show where they will go. A new crossing can let both trucks deliver in the same turn.
4. Deliver at least eight of each product by the end of turn ten. **Play again** or Enter resets
   the contracts, queues, credits and bridges. Try a different order.

You can pause the player and open **Save & undo** to download a checkpoint or undo a bridge.
A [checkpoint](../decisions/0052-portable-checkpoints.md) reconstructs the same turn and any
travel already in progress. A new successful purchase closes the redo branch.

## Why the two outcomes differ

The [dispatch system](../../examples/tidecross/src/lib.rs) uses the city builder's
[road graph](../decisions/0046-city-road-graph-from-cells.md) and [route solver](../decisions/0047-city-routes-astar-and-budget.md).
Each journey starts at a terminal on the west bank and ends opposite it on the east bank.
The system identifies the crossing in each selected path. If the two paths share it, priority
decides who travels. A truck without a path cannot block another truck. Delivery capacity
is a rule of this game. Each truck follows its route in 90 fixed steps at 30 Hz. The turn
waits for the player's next dispatch.

The two playtests use the same priorities. The first three dispatches earn eight credits.
The player can invest them or keep them.

| At frame 1000 | [Old bridge only](../../examples/tidecross/tests/congestion.toml) | [North on turn 4, south on turn 7](../../examples/tidecross/tests/repairs.toml) |
|---|---:|---:|
| Grain delivered | 4 | 8 |
| Timber delivered | 4 | 8 |
| Waiting per product | 6 | 2 |
| Credits after construction | 20 | 24 |
| Contracts | Missed | Filled |

```bash
cargo run --release -p tidecross -- inspect examples/tidecross --input tests/congestion.toml --frame 1000 --entity ledger
cargo run --release -p tidecross -- inspect examples/tidecross --input tests/repairs.toml --frame 1000 --entity ledger
```

The congestion test continues through a restart. Use the same frame for both inspections.
See the [opening board](../../examples/tidecross/tests/refs/harbor.png) and
[the two working crossings during a closure](../../examples/tidecross/tests/refs/shipping.png).

## Scope

This game reuses the city template and its budgets. Production is fixed, each crossing has one slot,
and trucks return to their starting point at the next dispatch. There is no return-trip traffic.
The [unit tests](../../examples/tidecross/src/tests.rs) also cover the opposite order of bridge
purchases, an unreachable terminal, and suppressing a purchase during replay.
