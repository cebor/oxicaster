/* A made-up sound card without any devices. Like a real one, it has an output into which
 * something is plugged or not, and it tells its changes without its properties.
 *
 * card NAME VENDOR PRODUCT, then on the standard input a line for each change: "plugged"
 * or "unplugged". */

#include <errno.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>

#include <pipewire/pipewire.h>
#include <spa/monitor/device.h>
#include <spa/monitor/utils.h>
#include <spa/param/param.h>
#include <spa/param/props.h>
#include <spa/pod/builder.h>
#include <spa/pod/filter.h>
#if __has_include(<spa/param/route.h>)
#include <spa/param/route.h>
#endif

/* Real cards count their hidden outputs too, so the first one is seldom 0. */
#define INDEX 3

struct card {
	struct spa_device device;
	struct spa_hook_list hooks;
	struct spa_param_info params[1];
	struct spa_dict_item items[4];
	struct spa_dict properties;
	bool is_plugged;
	struct pw_main_loop *loop;
};

static void tell(struct card *card, uint64_t change)
{
	struct spa_device_info info = SPA_DEVICE_INFO_INIT();
	info.change_mask = change;
	info.props = &card->properties;
	info.params = card->params;
	info.n_params = SPA_N_ELEMENTS(card->params);
	spa_device_emit_info(&card->hooks, &info);
}

static int add_listener(void *object, struct spa_hook *listener,
		const struct spa_device_events *events, void *data)
{
	struct card *card = object;
	struct spa_hook_list others;
	spa_hook_list_isolate(&card->hooks, &others, listener, events, data);
	tell(card, SPA_DEVICE_CHANGE_MASK_PROPS | SPA_DEVICE_CHANGE_MASK_PARAMS);
	spa_hook_list_join(&card->hooks, &others);
	return 0;
}

static int sync_card(void *object, int seq)
{
	struct card *card = object;
	spa_device_emit_result(&card->hooks, seq, 0, 0, NULL);
	return 0;
}

static int enum_params(void *object, int seq, uint32_t id, uint32_t start, uint32_t num,
		const struct spa_pod *filter)
{
	struct card *card = object;
	uint8_t buffer[1024];
	struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(buffer, sizeof(buffer));
	struct spa_result_device_params result = { .id = id, .index = INDEX, .next = INDEX + 1 };
	struct spa_pod *route;

	if (id != SPA_PARAM_Route)
		return -ENOENT;
	if (start > INDEX || num == 0)
		return 0;
	route = spa_pod_builder_add_object(&builder,
			SPA_TYPE_OBJECT_ParamRoute, id,
			SPA_PARAM_ROUTE_index, SPA_POD_Int(0),
			SPA_PARAM_ROUTE_direction, SPA_POD_Id(SPA_DIRECTION_OUTPUT),
			SPA_PARAM_ROUTE_device, SPA_POD_Int(0),
			SPA_PARAM_ROUTE_name, SPA_POD_String("output"),
			/* WirePlumber 0.5.13 fails without it. */
			SPA_PARAM_ROUTE_priority, SPA_POD_Int(100),
			SPA_PARAM_ROUTE_available, SPA_POD_Id(card->is_plugged
				? SPA_PARAM_AVAILABILITY_yes : SPA_PARAM_AVAILABILITY_no));
	if (spa_pod_filter(&builder, &result.param, route, filter) >= 0)
		spa_device_emit_result(&card->hooks, seq, 0, SPA_RESULT_TYPE_DEVICE_PARAMS, &result);
	return 0;
}

static int set_param(void *object, uint32_t id, uint32_t flags, const struct spa_pod *param)
{
	return -ENOTSUP;
}

static const struct spa_device_methods methods = {
	SPA_VERSION_DEVICE_METHODS,
	.add_listener = add_listener,
	.sync = sync_card,
	.enum_params = enum_params,
	.set_param = set_param,
};

static void hear(void *data, int fd, uint32_t mask)
{
	struct card *card = data;
	char line[64];
	if (fgets(line, sizeof(line), stdin) == NULL) {
		pw_main_loop_quit(card->loop);
		return;
	}
	card->is_plugged = strcmp(line, "plugged\n") == 0;
	card->params[0].flags ^= SPA_PARAM_INFO_SERIAL;
	tell(card, SPA_DEVICE_CHANGE_MASK_PARAMS);
}

int main(int argc, char *argv[])
{
	struct card card = { .is_plugged = true };
	struct pw_context *context;
	struct pw_core *core;

	if (argc != 4)
		return 2;
	pw_init(NULL, NULL);
	setvbuf(stdin, NULL, _IONBF, 0);
	card.items[0] = SPA_DICT_ITEM_INIT("media.class", "Audio/Device");
	card.items[1] = SPA_DICT_ITEM_INIT("device.name", argv[1]);
	card.items[2] = SPA_DICT_ITEM_INIT("device.vendor.id", argv[2]);
	card.items[3] = SPA_DICT_ITEM_INIT("device.product.id", argv[3]);
	card.properties = SPA_DICT_INIT_ARRAY(card.items);
	card.params[0] = SPA_PARAM_INFO(SPA_PARAM_Route, SPA_PARAM_INFO_READ);
	card.device.iface = SPA_INTERFACE_INIT(SPA_TYPE_INTERFACE_Device,
			SPA_VERSION_DEVICE, &methods, &card);
	spa_hook_list_init(&card.hooks);

	card.loop = pw_main_loop_new(NULL);
	context = pw_context_new(pw_main_loop_get_loop(card.loop), NULL, 0);
	core = pw_context_connect(context, NULL, 0);
	if (core == NULL)
		return 1;
	if (pw_core_export(core, SPA_TYPE_INTERFACE_Device, &card.properties, &card.device, 0) == NULL)
		return 1;
	pw_loop_add_io(pw_main_loop_get_loop(card.loop), 0, SPA_IO_IN | SPA_IO_HUP, false, hear, &card);
	pw_main_loop_run(card.loop);
	return 0;
}
