# Transaction Processing Engine

## Table of Contents

- [Usage](#usage)
- [Design](#design)
  - [Account-Level State Machine Architecture](#account-level-state-machine-architecture)
  - [Actor Model (Actix)](#actor-model-actix)
  - [Concurrency Model Modularity](#concurrency-model-modularity)
  - [Control Flow Model](#control-flow-model)
  - [Determinism](#determinism)
  - [Data Flow](#data-flow)
  - [Multi-Stream Ingestion Constraints](#multi-stream-ingestion-constraints)
  - [Type System](#type-system)
  - [Decimal Precision](#decimal-precision)
- [Design Rationale](#design-rationale-detailed-explanation-of-my-thought-process)
  - [Why Actor Model](#why-actor-model)
  - [Influence: IoC & State Machine Replication](#influence-state-machine-replication)
- [Assumptions](#assumptions)
- [Error Handling](#error-handling)
- [Correctness & Testing](#correctness--testing)
- [Efficiency](#efficiency)
- [Dependencies](#dependencies)
- [Limitations & Optimizations](#current-limitations)
- [Assumption Reference](#appepndix-assumptions-reference)
- [AI Usage Disclaimer](#ai-disclaimer)

## Usage

```bash
cargo build --release

cargo run --release -- transactions.csv > accounts.csv

cargo run --release -- batch1.csv batch2.csv > accounts.csv

cargo run --release -- ./test_data/ > accounts.csv

cargo test
```

### CLI

```
USAGE:
    transaction_processing_engine <INPUT>...

ARGS:
    <INPUT>...    One or more CSV files or directories

OPTIONS:
    -h, --help       Print help
    -V, --version    Print version
```


**Multi-csv input behavior:**
- Files processed sequentially in argument order
- Directories expanded to `.csv` files, sorted alphabetically (zero-pad filenames for numeric ordering, e.g., `file_01.csv`, `file_02.csv`). This wasn't necessary relative to the spec.

## Design

*Note on terminology: Throughout this document I use "actor model" terminology. Much of the content applies to message passing patterns more generally, but I've used actor terminology specifically because this codebase uses the Actix crate, which implements the actor pattern.*

*Note: Actix is a standalone actor framework for Rust, distinct from actix-web (the web framework built on top of it). This project uses only Actix for its actor primitives, not the web framework.*


### Account Level State Machine Architecture

Each client account is modeled as an independent state machine, encapsulating all state and history needed to process its transactions. There is no unified system engine or global ledger; instead, each account manages its own state and transaction history independently.

This design follows the spec closely:
- The spec is entirely account centric
- Transactions reference clients
- Disputes reference transactions belonging to that client
- Output is relative, singularly, to client state

The actor model makes this explicit: one actor = one account = one independent state machine


**Reasoning:**

- **Self contained processing:** Disputes reference transactions by ID without an amount field,  the actor must look up the original deposit. By storing deposit history per-actor, all information needed to process any message is local. No cross actor coordination required.

- **Isolation:** The spec guarantees transaction IDs are globally unique and clients can only dispute their own deposits. This maps directly to isolated actors; each owns its deposits, and client mismatch is handled implicitly (transaction not found -> ignore).

- **Minimal storage:** Only deposits are stored (withdrawals can't be disputed). Each stored transaction is just an amount and a state enum. Memory scales with unique clients × deposits per client, not total transaction volume. 

- **Sequential correctness (relative to spec and input):** The spec states transactions are chronologically ordered in the file. Actix actor mailboxes are inherently FIFO, preserving this ordering, while allowing concurrent processing across clients.

### Actor Model (Actix)


Each client account is represented by a dedicated actor. This provides:

- **Data isolation:** Actor owns its state; no cross client access possible
- **Implicit validation:** Client mismatch on disputes is structurally impossible
- **Mailbox serialization:** Messages to an actor are processed sequentially, guaranteeing transaction ordering per client without explicit locking

The actor wraps an `Account` struct that implements the core state machine logic. This separation allows unit testing the state machine without actor infrastructure.

**NOTE:** I've included a more thorough description of my reasoning behind the application of a message passing pattern in the rationale section of this document.

### Concurrency Model Modularity

A design goal was to structure the system such that actix could be swapped for another concurrency model (tokio channels, async-std, sync with mutexes, etc.) without major refactoring. This is achieved by:

- **Account as a pure engine:** All business logic lives on `Account` methods, with no actix dependencies
- **Actor as a thin wrapper:** `AccountActor` is just actix boilerplate that delegates to `Account`
- **Clean boundary:** The only actix specific code is in `account.rs` (Actor/Handler traits), isolated from the core state machine

To swap concurrency models, you'd replace `AccountActor` while keeping `Account` unchanged.

### Control Flow Model

The architecture exhibits **partial Inversion of Control**:

- **Ingestion (linear):** CSV driven iteration controls when messages are sent
- **Processing (IoC):** Framework invokes handlers when messages arrive; handlers only control *what* happens, not *when*

This separation means actor handlers are already designed for full IoC. If concurrent input streams were added, only the ingestion layer would change.

### Determinism

Handlers are pure state transition functions: `(State, Message) -> State`

- No I/O, randomness, or timestamps in handlers
- Same input CSV → Same output (single-threaded ingestion)
- Enables property based testing and deterministic replay

### Data Flow

1. **Parse:** CSV row → `NormalizedTx` (serde + csv crate)
2. **Validate:** `NormalizedTx` → `Option<ValidatedTx>` (semantic checks)
3. **Route:** ValidatedTx → actor for `tx.client`
4. **Process:** Actor handles message, mutates internal state
5. **Collect:** Query all actors for `State`, await responses
6. **Output:** Write CSV to stdout (one row per client)

### Multi-Stream Ingestion Constraints

The spec asks: "What if your code was bundled in a server, and these CSVs came from thousands of concurrent TCP streams?"

Multi-stream ingestion cannot be safely supported without additional protocol guarantees. The spec guarantees transactions are "chronologically ordered in the file"; but with multiple streams, that global ordering is lost.

**Parallel ingestion fails:** Concurrent reads create race conditions where a dispute may arrive before its deposit.

**Sequential ingestion also fails:** Even reading streams one at a time, the correct interleaving can not be known. Stream B's dispute might reference Stream A's deposit, but without sequence numbers the order of transactions can't be reconstructed prior to processing.

**Transaction IDs can't help:** The spec explicitly states tx IDs are "not guaranteed to be ordered" — they're unique identifiers, not sequence numbers. Therefore, they can't be used to reconstruct chronological ordering across streams.

Without upstream provided sequence numbers, correct multi-stream ingestion is impossible.

**Possible Solutions for distributed source, concurrent multi-stream ingestion (not implemented):**
- Stream affinity
  - Route each client to a single upstream connection, ensuring per-client ordering
  - Requires upstream coordination
- Sequence numbers
  - Per-client counters allowing actors to buffer and reorder out-of-sequence messages
  - Adds timeout handling complexity
- Total order multicast
  - Global ordering established at network layer before ingestion
  - Infrastructure complexity


*Note: Timestamps may work for single source scenarios (multiple streams from one machine with a single clock), but you'd still need to buffer messages and wait before processing to handle out-of-order arrivals. Stream processing systems solve this with watermarks (a promise that nothing older than time X will arrive) but at that point you're trading latency for correctness. This breaks down entirely with distributed senders where independent clocks make timestamps unreliable.*

**Current implementation:** Single threaded ingestion, parallel actor processing. Correct for file-based input.

### Type System

**Newtypes** for compile-time safety:
```rust
pub struct ClientId(pub u16);
pub struct TxId(pub u32);
```
Prevents accidentally mixing client IDs with transaction IDs.

**Two-stage parsing** (`NormalizedTx` → `ValidatedTx`):
- `NormalizedTx`: Raw strings from CSV, serde-deserializable
- `ValidatedTx`: Parsed types, validated amounts, ready for processing

This separation is intentional to support non-CSV or multi-source ingestion in the future. The pipeline accepts `Iterator<Item = NormalizedTx>`, and any source can implement `Into<NormalizedTx>` on their data type to integrate with the pipeline. This allows different sources (file, TCP, other network protocols) to provide their own types that normalize to this format. The validation stage is source agnostic.

**Enum matching:** `TxType` and `TxState` enums force handling all variants. No wildcard patterns in critical match statements. Adding a variant causes compile errors at all decision points.

### Decimal Precision

Using `rust_decimal` crate for exact decimal arithmetic:

- Input: up to 4 decimal places (values with >4 places are truncated)
- Internal: `rust_decimal::Decimal` (96-bit, 28-29 significant digits)
- Output: up to 4 decimal places

**Truncation behavior:** 
- Input values exceeding 4 decimal places are truncated. 
- Matches spec, reduces correctness risk and reduces complexity. 
- Truncation always moves toward zero, it never creates money.


## Design Rationale (detailed explanation of my thought process)

This is admittedly a simplistic example of the actor model, but the architecture demonstrates the value of message passing as a concurrency abstraction. The processor handles transactions concurrently: each actor processes its mailbox independently, giving us parallel progress across clients. Basic profiling (not extensive, would require further analysis for confirmation) showed that the bottleneck for file based input was very likely the sequential CSV ingestion, not actor processing. This level of concurrency is overkill for a 65k-row file, but I designed it this way to make the processor plausibly capable of handling multiple TCP streams concurrently; if the sequential ordering problem was solved (as noted in the Multi-Stream Ingestion Constraints section), the processing layer is already parallel.

### Why Actor Model

I chose an actor based architecture for two reasons:

First: (some of this is mentioned in above sections) it's a clean fit for the problem. Each client account is independent; has its own balance, its own transaction history, its own dispute state. Making each client account an actor means there's no shared state between clients, no locks, no chance of one client's operation accidentally touching another's data. The isolation is structural, not just convention.

Each Account is really just a state machine where handlers are pure functions from current state plus message to new state. The actor is just the delivery mechanism. Concurrency falls out naturally, actors process their own mailboxes independently, allowing you to have parallel progress across clients without sacrificing ordering within a client.

Second: in my opinion message passing is one of the most natural, ergonomic ways to write concurrent Rust, though obviously not the only way. The language actively fights you when you try to share mutable state, unless otherwise required it shouldn't be done. The alternative is more complex lockless strategies, which weren't a good fit here for obvious reasons (though the critical paths in code I've written at my current company are nearly all lockless, using system level primitives, etc). Message passing works within ownership constraints; you move data into a message, send it, the receiver then owns it. No shared references, no data races by construction. This matches the Actix model, where each actor owns its state exclusively. Messages move into handlers. The type system enforces isolation that would be runtime invariants in other languages. For a problem where client state must be isolated and transactions processed atomically, the actor model and Rust's ownership semantics reinforce each other.

### Why Actix Specifically
I used Actix because I'm familiar with it and its mailbox queue processing algo (FIFO) naturally fits this problem. For a toy engine where the focus is on design and logic rather than production infrastructure, it does the job well. In production, I'd probably move away from Actix. There's a spectrum of alternatives depending on how much control you need.

The middle ground is building on tokio channels. Actors can be implemented over most, if not all, Rust async runtimes; from my understanding it is async runtime agnostic. Frameworks like Actix add conveniences, but the fundamental pattern is simple enough to implement on top of any async runtime that gives you channels and task spawning (NOTE: there may be some limitations regarding threading constraints in async runtimes that are !Send (glommio), but this is a constraint, not a barrier. The implication is actors are thread bound which creates positive and negative trade-offs). With tokio, you get manual control over mailbox behavior (backpressure, queue depth, bounded vs unbounded) without major changes to the runtime task scheduling model.

If latency became critical, I'd look at something like glommio. It's built on io_uring from the ground up and uses a thread-per-core model rather than work stealing. That means more predictable latency (no scheduler jitter from task migration between threads), better cache locality, and fewer syscalls for I/O operations. You're building actors from even more primitive pieces, but the runtime itself is designed for the kind of high-throughput, low-latency work that financial systems often need. The tradeoff is a smaller ecosystem and more infrastructure decisions falling on you.

### Influence: State Machine Replication

The design was partially informed by Jane Street's *Signals and Threads* podcast episode ["State Machine Replication, and Why You Should Care"](https://signalsandthreads.com/state-machine-replication-and-why-you-should-care/), which describes their Concord and Aria systems. 

The core insight is modeling each entity as an independent, deterministic state machine that processes messages sequentially and updates its state. Our implementation maps this directly: one actor = one account = one state machine.

Determinism is a key constraint. Handlers are pure functions: `(Account, Transaction) -> Account` with no I/O, randomness, or timestamps. Same input produces identical output, enabling reliable testing and deterministic replay. The architecture also exhibits partial inversion of control, CSV driven ingestion, but the framework invokes handlers when messages arrive. All state is explicit in the `Account` struct, making testing straightforward: inject messages, inspect state.

The podcast also addresses the multi-stream ordering problem as discussed earlier. Their production solution involves sequence numbers and dedicated sequencer modules. The toy engine takes the simpler path; sequential ingestion preserves chronological ordering, sufficient given the spec's single file guarantee.

*Note: The "replication" aspect of state machine replication doesn't apply here, this is a single process system. However, the deterministic state machine design would enable replication in a distributed scenario. e.g. given the same message sequence, and a single source of truth, replicas could arrive at identical state.*


## Assumptions

The spec leaves certain behaviors undefined. These assumptions guide the implementation:

### Transaction Handling

- Only deposits can be disputed
  - Spec overview describes reversing deposits; withdrawals cannot be "un-withdrawn"
- Negative available balance allowed
  - Real banks allow overdraft after reversals; rejecting disputes would let users keep disputed funds
- Client can only dispute own transactions
  - Cross-client disputes would be either errors or attacks; handled implicitly via actor isolation
- Duplicate tx IDs: first wins, ignore subsequent
  - Spec states tx IDs are globally unique: defensive handling

### Account Behavior

- Locked accounts block withdrawals
  - Standard fraud prevention
- Locked accounts allow deposits
  - Incoming funds are not a risk
- Locked accounts block new disputes
  - Conservative approach for compromised accounts

### Transaction State Machine

- Resolved transactions are terminal
  - Spec says resolve/chargeback require tx to be "under dispute"; once resolved, it's no longer under dispute
- Chargedback transactions are terminal
  - Same as above; additionally, account is locked

**Why no re-dispute?** Our processing engine is deterministic and infallible at the business logic level. Once a dispute passes validation, moving funds to held always succeeds—no external calls can fail, no resource limits can be hit. If a dispute was processed and then resolved, that resolution was a deliberate external decision. A second dispute on the same transaction would be either an error on the partner's side (ignore per spec) or an attempt to game the system (ignore for safety).

### Spec Ambiguity: Client Creation

*Important Note: If this assumption is incorrect, there is a possibility of test failure. If a test sends only non-deposit transactions (withdrawal, dispute, resolve, chargeback) for a given client and expects a zero'd out account row in the output (e.g., `client_id,0,0,0,false`), my implementation would fail—no client would be created and no row would appear.*

The spec says "If a client doesn't exist create a new record" but also "If the tx specified doesn't exist you can ignore it." Our interpretation:

- Deposit: Only deposits create new clients. This is the natural account-opening trigger.
- Withdrawal: Requires existing client. The spec's language ("If a client does not have sufficient available funds") assumes an existing client. A bank would not create a new account from a withdrawal request. Creating clients on withdrawals would produce phantom zero-balance rows in output.
- Dispute/Resolve/Chargeback: Requires existing client. A non-existent client has no transactions, so the referenced tx cannot exist, ignore per spec.

## Error Handling

The spec instructs us to "ignore" invalid operations and "assume this is an error on our partner's side." I've interpreted this as:

- **Silent skip:** Do not output errors to stdout (reserved for account state)
- **Continue processing:** One bad row should not halt the entire file
- **No panics:** User provided data should never crash the program

### Three-Stage Error Handling

- Parse: malformed CSV, type conversion failure
  - Skip row, continue
- Validate: missing required amount, negative/zero amount, invalid type
  - Skip row, continue
- Process: business rule failure (tx not found, wrong state, locked, etc.)
  - Silently ignore, continue

Errors are not logged to stderr to keep output clean for piping. This could be changed with a `--verbose` flag if desired.

## Correctness & Testing

### Testing Philosophy

**Compile-time guarantees** (no tests needed):
- Type safety: `ClientId(u16)` vs `TxId(u32)` newtypes prevent mixing
- Enum exhaustiveness: All `TxType`/`TxState` variants must be handled
- Option handling: `tx.amt` forces explicit handling of missing amounts
- Decimal precision: `rust_decimal` type, not floating point

**Runtime tests** verify:
- Transaction type string parsing (case insensitivity, invalid rejection)
- Amount parsing, truncation, zero/negative rejection
- State machine transitions
- Integration behavior (CSV in -> stdout out)

### Black Box Testing

Per the spec's requirement to run the binary directly, I wrote a script to generate varying test inputs, as well as expected output data (the input/expected_output data from the script is included in `data/`). I then ran the input data through the compiled binary and compared the output csv to the script's expected output.

This is a testing strategy I've used at my current company for power quality classification algorithms (over both historical data and live streamed data running through an active pipeline). The script should generate a dataset that's mostly legitimate, then inject known errors at controlled rates.

The test generated ~65k transactions:
- Majority were valid operations (deposits, withdrawals, disputes, resolves, chargebacks) that build up realistic client state
- ~50-100 instances of each error type (as defined in Rust testing) are injected throughout

*Note: The version of test_input.csv uploaded to GitHub has 10k records. The filenames `data/test_input.csv` and `data/test_expected_output.csv` are hardcoded in the `generated_test_data` integration test. The CSV files can be modified and the test will still run, provided the filenames remain the same.*

To verify correctness against the test data uploaded to github, run `cargo test` or . The `test_against_input_csv` test runs the binary against the input file and compares output to expected results.


## Efficiency

### Streaming Architecture

CSV ingestion is fully streaming with O(1) memory relative to file size:
- `csv::Reader<File>` uses internal buffering (8KB default)
- `deserialize()` returns a lazy iterator, parsing one record at a time
- No collection into intermediate `Vec`s

### Performance

Quick benchmarks on Apple Silicon (release build):
- 1M transactions
  - ~0.56s, ~1.8M tx/sec
- 10M transactions
  - ~5.3s, ~1.9M tx/sec

Shows linear scaling. Based on concurrenc model, any bottleneck is likely sequential CSV ingestion/parsing, not actor processing (though this isn't formally confirmed with proper profiling). 

### Memory

- Actors
  - `HashMap<u16, Addr<AccountActor>>`, max 65K actors
- Per-actor state
  - `Account` struct, ~48 bytes per client
- Transactions
  - Per-actor `HashMap<u32, StoredTx>`, only deposits stored

- 10M transactions (279 MB file) -> ~31 MB peak RSS
- Memory scales with unique client count (actors), not file size
- Confirms streaming works,  file size does not dictate memory footprint

### CPU

All operations are O(1):
- Actor lookup: HashMap by client_id
- Transaction lookup: HashMap by tx_id within actor
- No sorting, no searching

## Dependencies

- `clap` 
- `actix`: actor framework
- `actix-rt`: actix async runtime
- `serde`
- `csv`
- `rust_decimal`: Exact decimal arithmetic
- `rust_decimal_macros`
  - `dec!()` macro for test literals

Minimal dependencies, all well-established crates.


### Current Limitations

- **Potential OOM bug with unbounded transaction history:** Each `Account` stores deposits in a `HashMap<TxId, StoredTx>` for dispute lookups. Transactions are never removed, even after reaching terminal states (Resolved/ChargedBack). With sufficient deposit volume, this will eventually exhaust memory. Testing with 10M transactions showed ~31MB peak RSS, which was acceptable for this exercise. A production system would likely use persistent storage rather than in-memory HashMaps, making this a non-issue. One quick fix within the current architecture would be to prune transactions in terminal states (they can't be disputed again), but time constraints prevented implementation. An alternative solution would be specific logic for transaction expiry, followed by removal from HashMap.
- **No persistence:** All state is lost when program exits

### Potential Optimizations

- **Batch output:** Collect states and write in single pass vs. per-actor serialization
- **Actor pooling:** For extremely high client counts, pool actors with LRU eviction
- **Time-based retention:** Configurable dispute window for memory management

### Extensions Implemented Beyond the Spec

- Directory input support (alphabetical ordering; zero-pad filenames for numeric order)
- Multiple file arguments
- Flexible CSV parsing (extra columns ignored, whitespace trimmed)


## Appendix: Assumption Reference

| ID | Assumption |
|----|------------|
| A1 | Only deposits can be disputed |
| A2 | Negative available balance allowed |
| A3 | Client can only dispute own transactions |
| A4 | Locked accounts block withdrawals |
| A5 | Locked accounts allow deposits |
| A6 | Duplicate tx IDs: first wins, ignore subsequent |
| A7 | Resolved transactions are terminal |
| A8 | Chargedback transactions are terminal |
| A9 | Locked accounts block new disputes |

*These IDs are referenced in code comments and test names within the codebase. Not all assumptions are included in the reference list, only assumptions that required the simplified notation within the codebase*



### AI Disclaimer
The codebase is my own work, with the exception of IDE boilerplate autocomplete. I used an LLM as a sounding board for sanity checking my design plan, interpreting the spec relative to my implementation, and working through ambiguities in the spec that were found during development.

The README was initially formatted with AI assistance based on notes/comments that I wrote during the planning phase, as well as notes taken after realizations or thoughts I had while coding (edge cases, design variants, etc.). After initial formatting, nearly all the text contained within the README was re-written; the thoughts expressed, detailed technical content and language are mine. After completing the README, an LLM was used to generate the markdown formatting for the Assumptions Reference table (NOTE: the prompt for this request was a copy and paste of the document's Assumptions section).

