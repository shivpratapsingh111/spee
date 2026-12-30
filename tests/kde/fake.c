// stdin: "k code 0|1", "p x y", "b 0|1"
#include <stdio.h>
#include <string.h>
#include <wayland-client.h>
#include "fake.h"
static struct org_kde_kwin_fake_input *f;
static void g(void*d,struct wl_registry*r,uint32_t n,const char*i,uint32_t v){if(!strcmp(i,"org_kde_kwin_fake_input"))f=wl_registry_bind(r,n,&org_kde_kwin_fake_input_interface,v<4?v:4);}
static void x(void*d,struct wl_registry*r,uint32_t n){}
static const struct wl_registry_listener L={g,x};
int main(){struct wl_display*d=wl_display_connect(0);if(!d)return 1;struct wl_registry*r=wl_display_get_registry(d);wl_registry_add_listener(r,&L,0);wl_display_roundtrip(d);if(!f){puts("no fake input");return 2;}
org_kde_kwin_fake_input_authenticate(f,"t","t");wl_display_roundtrip(d);puts("ok");fflush(stdout);char c;double a,b;
while(scanf(" %c",&c)==1){if(c=='k'){scanf("%lf %lf",&a,&b);org_kde_kwin_fake_input_keyboard_key(f,a,b);}else if(c=='p'){scanf("%lf %lf",&a,&b);org_kde_kwin_fake_input_pointer_motion_absolute(f,wl_fixed_from_double(a),wl_fixed_from_double(b));}else if(c=='b'){scanf("%lf",&a);org_kde_kwin_fake_input_button(f,272,a);}wl_display_roundtrip(d);puts("ok");fflush(stdout);}}
