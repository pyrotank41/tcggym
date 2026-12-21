export function association(prefix) {
  if (!/^[A-Z0-9]{10}$/.test(prefix)) throw new Error('Invalid Apple application identifier prefix')
  return { applinks: { details: [{ appIDs: [prefix + '.org.tcggym.desktop'], components: [{ '/': '/download/', '#': 'import-onepiece-v1=*' }] }] } }
}
