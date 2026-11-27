const test = require('node:test');
const assert = require('node:assert/strict');
const { xdr } = require('@stellar/stellar-sdk');
const { parseEvent } = require('../dist/parse.js');
const {
  registerContract,
  registerAllHandlers,
  isRegisteredContract,
  extractContractId,
  processEvent,
} = require('../dist/events/index.js');
const { prisma } = require('../dist/db.js');
const { handleMortgageEvent } = require('../dist/events/mortgage.js');

test('parseEvent extracts event name, topic values, and payload', () => {
  const topics = [
    xdr.ScVal.scvSymbol('PropertyRegistered'),
    xdr.ScVal.scvU64(new xdr.Uint64(1n)),
  ];
  const value = xdr.ScVal.scvVec([
    xdr.ScVal.scvAddress(
      xdr.ScAddress.scAddressTypeAccount(
        xdr.PublicKey.publicKeyTypeEd25519(Buffer.alloc(32, 1)),
      ),
    ),
    xdr.ScVal.scvI128(new xdr.Int128Parts({ hi: 0n, lo: 100000n })),
    xdr.ScVal.scvSymbol('US'),
  ]);

  const parsed = parseEvent(topics, value);
  assert.equal(parsed.name, 'PropertyRegistered');
  assert.equal(parsed.topicValues.length, 1);
  assert.equal(parsed.topicValues[0], 1n);
  assert.ok(Array.isArray(parsed.data));
  assert.equal(parsed.data[1], 100000n);
  assert.equal(parsed.data[2], 'US');
});

test('processEvent routes to registered contract handler', async () => {
  let handlerCalled = false;
  let receivedTopic = null;
  let receivedData = null;

  registerContract('mock_contract_id', {
    StatusUpdated: async (data, topics, ledger) => {
      handlerCalled = true;
      receivedTopic = topics[0];
      receivedData = data;
    },
  });

  const topics = [
    xdr.ScVal.scvSymbol('StatusUpdated'),
    xdr.ScVal.scvU64(new xdr.Uint64(42n)),
  ];
  const value = xdr.ScVal.scvSymbol('UnderMaintenance');

  await processEvent('mock_contract_id', topics, value, 100);

  assert.equal(handlerCalled, true);
  assert.equal(receivedTopic, 42n);
  assert.equal(receivedData, 'UnderMaintenance');
});

test('extractContractId handles string, Contract-like object, and nullish values', () => {
  assert.equal(extractContractId('CABC123'), 'CABC123');
  assert.equal(extractContractId({ contractId: () => 'CXYZ789' }), 'CXYZ789');
  assert.equal(extractContractId(null), null);
  assert.equal(extractContractId(undefined), null);
});

test('registerAllHandlers registers all 8 contract IDs', () => {
  const ids = {
    propertyRegistry: 'C_PROP_REG',
    fractionVault: 'C_FRAC_VAULT',
    rentDistributor: 'C_RENT_DIST',
    mortgagePool: 'C_MORT_POOL',
    complianceRegistry: 'C_COMP_REG',
    governance: 'C_GOV',
    oracleAdapter: 'C_ORACLE',
    paymentBridge: 'C_PAY_BRIDGE',
  };
  registerAllHandlers(ids);
  for (const id of Object.values(ids)) {
    assert.equal(isRegisteredContract(id), true);
  }
  assert.equal(isRegisteredContract('mortgagePool'), false);
});

test('handleMortgageEvent repaid keeps loan Active on partial repayment and sets Repaid on full', async () => {
  const originalFindUnique = prisma.loan.findUnique;
  const originalUpdate = prisma.loan.update;
  let lastUpdate = null;

  try {
    prisma.loan.findUnique = async () => ({ id: 1n, amount: 50000n });
    prisma.loan.update = async (args) => {
      lastUpdate = args;
      return args.data;
    };

    // Partial repayment of 10,000 leaves 40,000 and status Active
    await handleMortgageEvent('repaid', ['GBORROWER', 10000n], [1n], 100);
    assert.equal(lastUpdate.data.amount, 40000n);
    assert.equal(lastUpdate.data.status, 'Active');

    // Over/full repayment (e.g. principal + interest = 52,500) clamps to 0n and sets Repaid
    await handleMortgageEvent('repaid', ['GBORROWER', 52500n], [1n], 101);
    assert.equal(lastUpdate.data.amount, 0n);
    assert.equal(lastUpdate.data.status, 'Repaid');
  } finally {
    prisma.loan.findUnique = originalFindUnique;
    prisma.loan.update = originalUpdate;
  }
});
