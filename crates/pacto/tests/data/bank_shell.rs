//! A shell for the stores of `bank`, kept in memory, and what the generated `transfer` does with it.

use bank::bank::{open_session, transfer, Account, Stores, Teller, Transaction};
use bank::errors::Error;
use std::collections::BTreeMap;

type Key = (u16, u32);

#[derive(Default)]
struct Memory {
    accounts: BTreeMap<Key, Account>,
    refuse_commit: bool,
    begun: u32,
    committed: u32,
}

struct Pending<'a> {
    memory: &'a mut Memory,
    saved: BTreeMap<Key, Account>,
}

impl Stores for Memory {
    type Transaction<'a> = Pending<'a>;

    fn begin(&mut self) -> Pending<'_> {
        self.begun += 1;
        Pending { memory: self, saved: BTreeMap::new() }
    }
}

impl Transaction for Pending<'_> {
    fn load_accounts(&mut self, branch: u16, number: u32) -> Option<Account> {
        self.saved.get(&(branch, number)).or_else(|| self.memory.accounts.get(&(branch, number))).copied()
    }

    fn save_accounts(&mut self, branch: u16, number: u32, value: Account) {
        self.saved.insert((branch, number), value);
    }

    fn commit(self) -> bool {
        if self.memory.refuse_commit {
            return false;
        }
        self.memory.committed += 1;
        self.memory.accounts.extend(self.saved);
        true
    }
}

fn bank() -> (Memory, Teller) {
    let mut memory = Memory::default();
    memory.accounts.insert((1, 10), Account::new(500, 1000).unwrap());
    memory.accounts.insert((1, 20), Account::new(900, 1000).unwrap());
    let (_, teller) = open_session(7).unwrap();
    (memory, teller)
}

fn balances(memory: &Memory) -> (u64, u64) {
    (memory.accounts[&(1, 10)].balance(), memory.accounts[&(1, 20)].balance())
}

#[test]
fn a_transfer_moves_the_money_once() {
    let (mut memory, teller) = bank();
    assert_eq!(transfer(&mut memory, &teller, 1, 10, 20, 100), Ok(400));
    assert_eq!(balances(&memory), (400, 1000));
    assert_eq!((memory.begun, memory.committed), (1, 1));
}

#[test]
fn the_same_account_twice_is_refused_before_anything_is_opened() {
    let (mut memory, teller) = bank();
    assert_eq!(transfer(&mut memory, &teller, 1, 10, 10, 100), Err(Error::Rejected));
    assert_eq!(balances(&memory), (500, 900));
    assert_eq!(memory.begun, 0);
}

#[test]
fn an_account_that_is_not_there_is_the_declared_error() {
    let (mut memory, teller) = bank();
    assert_eq!(transfer(&mut memory, &teller, 1, 10, 99, 100), Err(Error::UnknownAccount));
    assert_eq!(transfer(&mut memory, &teller, 2, 10, 20, 100), Err(Error::UnknownAccount));
    assert_eq!((balances(&memory), memory.committed), ((500, 900), 0));
}

#[test]
fn an_error_of_the_proved_operation_saves_nothing() {
    let (mut memory, teller) = bank();
    assert_eq!(transfer(&mut memory, &teller, 1, 10, 20, 600), Err(Error::InsufficientBalance));
    assert_eq!(transfer(&mut memory, &teller, 1, 10, 20, 200), Err(Error::LimitExceeded));
    assert_eq!((balances(&memory), memory.committed), ((500, 900), 0));
}

#[test]
fn a_transaction_that_does_not_commit_changes_nothing() {
    let (mut memory, teller) = bank();
    memory.refuse_commit = true;
    assert_eq!(transfer(&mut memory, &teller, 1, 10, 20, 100), Err(Error::Aborted));
    assert_eq!(balances(&memory), (500, 900));
}
