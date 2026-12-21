import { test } from 'node:test'
import assert from 'node:assert/strict'
import { association } from '../src/association.mjs'

test('association is limited to the approved route', () => {
  assert.throws(() => association(''))
  assert.deepEqual(association('ABCDE12345').applinks.details, [
    { appIDs: ['ABCDE12345.org.tcggym.desktop'], components: [{ '/': '/download/', '#': 'import-onepiece-v1=*' }] }])
})
