// devices.html's own file, so the page works as an extension's too, where Chrome runs no script in the page.
const requests = {
  usb: () => navigator.usb.requestDevice({ filters: [] }),
  serial: () => navigator.serial.requestPort(),
  hid: () => navigator.hid.requestDevice({ filters: [] }).then((devices) => {
    if (!devices.length) throw { name: "none" };
  }),
  bluetooth: () => navigator.bluetooth.requestDevice({ acceptAllDevices: true }),
};
for (const button of document.querySelectorAll("button")) {
  const name = button.textContent;
  button.addEventListener("click", async () => {
    document.title = `${name} asked`;
    try {
      await requests[button.id]();
      document.title = `${name} chosen`;
    } catch (error) {
      document.title = `${name} refused ${error.name}`;
      console.log(`${name}: ${error}`);
    }
  });
}
